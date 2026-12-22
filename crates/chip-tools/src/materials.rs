//! Curated project-level workpiece material physics catalog, custom material overrides,
//! and deterministic cutter-preset matching (`chip-tools`).

use serde::{Deserialize, Serialize};

use crate::{
    feeds_speeds::{
        CuttingPreset, feed_from_chipload, rpm_from_surface_speed, surface_speed_from_rpm,
    },
    model::{CoolantMode, CutterGeometry, Tool},
};

/// Canonical built-in workpiece material IDs.
pub const ALUMINUM_6061_T6_ID: &str = "aluminum-6061-t6";
pub const ALUMINUM_6063_T5_ID: &str = "aluminum-6063-t5";
pub const ALUMINUM_7075_T6_ID: &str = "aluminum-7075-t6";
pub const BRASS_C360_ID: &str = "brass-c360";
pub const ACETAL_DELRIN_ID: &str = "acetal-delrin";
pub const ACRYLIC_PMMA_ID: &str = "acrylic-pmma";
pub const HDPE_PLASTIC_ID: &str = "hdpe-plastic";
pub const MACHINABLE_WAX_ID: &str = "machinable-wax";
pub const HARDWOOD_PLYWOOD_ID: &str = "hardwood-plywood";
pub const MDF_ID: &str = "mdf";
pub const G10_CARBON_FIBER_ID: &str = "g10-carbon-fiber";
pub const EPOXY_TOOLING_BOARD_ID: &str = "epoxy-tooling-board";
pub const MILD_STEEL_1018_ID: &str = "mild-steel-1018";

/// Default fallback workpiece material ID when a project does not specify one.
pub const DEFAULT_WORKPIECE_MATERIAL_ID: &str = ALUMINUM_6061_T6_ID;

/// Sentinel ID for user-defined custom workpiece materials.
pub const CUSTOM_WORKPIECE_MATERIAL_ID: &str = "custom";

/// Virtual operation `preset_id` sentinel indicating that cutting parameters are dynamically
/// synthesized from `(Tool, WorkpieceMaterialProfile, Option<machine_max_rpm>)` via
/// [`derive_preset_for_material`].
pub const AUTO_MATERIAL_PRESET_ID: &str = "__auto_material__";

/// Returns `true` when `id` is the virtual [`AUTO_MATERIAL_PRESET_ID`] sentinel.
#[inline]
pub fn is_auto_material_preset_id(id: Option<&str>) -> bool {
    id.is_some_and(|s| s == AUTO_MATERIAL_PRESET_ID)
}

/// High-level material family used to group the curated catalog and provide fallback
/// preset-matching semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialCategory {
    Aluminum,
    NonFerrousMetal,
    Steel,
    Plastic,
    Wood,
    Composite,
    Custom,
}

impl MaterialCategory {
    /// Display order of built-in material categories in UI selectors.
    pub const BUILTIN_ORDER: [Self; 6] = [
        Self::Aluminum,
        Self::NonFerrousMetal,
        Self::Plastic,
        Self::Wood,
        Self::Composite,
        Self::Steel,
    ];

    /// Human-readable category heading.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Aluminum => "Aluminum",
            Self::NonFerrousMetal => "Non-Ferrous Metal",
            Self::Steel => "Steel",
            Self::Plastic => "Engineering Plastic",
            Self::Wood => "Wood & Sheet Goods",
            Self::Composite => "Composite / PCB",
            Self::Custom => "Custom",
        }
    }

    const fn fallback_tokens(self) -> &'static [&'static str] {
        match self {
            Self::Aluminum => &["aluminum", "aluminium", "alu"],
            Self::NonFerrousMetal => &["brass", "bronze", "copper", "non-ferrous"],
            Self::Steel => &["steel", "stainless", "ferrous", "iron"],
            Self::Plastic => &[
                "plastic", "acetal", "delrin", "acrylic", "pmma", "hdpe", "polymer", "nylon", "wax",
            ],
            Self::Wood => &["wood", "plywood", "birch", "hardwood", "mdf"],
            Self::Composite => &[
                "composite",
                "fr4",
                "pcb",
                "g10",
                "carbon",
                "cfrp",
                "epoxy",
                "tooling board",
            ],
            Self::Custom => &[],
        }
    }
}

/// Curated physical cutting-mechanics profile for a workpiece stock material.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkpieceMaterialProfile {
    /// Canonical stable slug (e.g., `"aluminum-6063-t5"` or `"custom"`).
    pub id: String,
    /// Human-readable material label.
    pub name: String,
    /// Material category for grouping and fallback preset matching.
    pub category: MaterialCategory,
    /// Concise machinist guidance notes (chip evacuation, welding risk, cutter choice).
    pub notes: String,
    /// Specific cutting energy `u_s` in `W*s/mm^3` (`= J/mm^3`).
    pub specific_cutting_energy_w_s_mm3: f64,
    /// Specific cutting force `K_c` in `N/mm^2` (`= MPa`) for radial/tangential force & bending stress.
    pub specific_cutting_force_n_mm2: f64,
    /// Radial-to-tangential cutting force ratio `k_r = F_r / F_t`.
    pub radial_force_ratio: f64,
    /// Minimum uncut chip thickness `h_min` (`mm`) below which rubbing/chip-welding occurs.
    pub min_chip_thickness_mm: f64,
    /// Recommended upper chipload sanity multiplier relative to tool diameter (`fz_max ~ factor * D`).
    pub max_recommended_chipload_factor: f64,
    /// Recommended carbide peripheral surface speed envelope `(min, max)` in `m/min`.
    pub recommended_sfm_range_m_min: (f64, f64),
    /// `true` for ductile/gummy alloys and thermoplastics prone to flute chip-welding on dry or thin cuts.
    pub gummy_chip_weld_risk: bool,
    /// Recommended coolant / chip-evacuation mode.
    pub preferred_coolant: CoolantMode,
    /// Deterministic fuzzy-matching tokens ordered from most specific to most general.
    #[serde(skip)]
    pub preset_match_keywords: &'static [&'static str],
}

/// Project-level workpiece material reference stored in `.chip.toml`.
///
/// References either a read-only built-in profile ID (e.g., `"aluminum-6063-t5"`) or `"custom"`
/// with optional physics overrides omitted from TOML when `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectMaterialSelection {
    pub material_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_specific_cutting_energy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_specific_cutting_force: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_min_chip_thickness_mm: Option<f64>,
}

impl ProjectMaterialSelection {
    /// Selects a built-in material profile by its canonical ID with no custom overrides.
    pub fn builtin(material_id: impl Into<String>) -> Self {
        Self {
            material_id: material_id.into(),
            custom_name: None,
            custom_specific_cutting_energy: None,
            custom_specific_cutting_force: None,
            custom_min_chip_thickness_mm: None,
        }
    }

    /// Creates a custom workpiece material selection with explicit physics parameters.
    pub fn custom(
        name: impl Into<String>,
        specific_cutting_energy_w_s_mm3: f64,
        specific_cutting_force_n_mm2: f64,
        min_chip_thickness_mm: f64,
    ) -> Self {
        Self {
            material_id: CUSTOM_WORKPIECE_MATERIAL_ID.to_string(),
            custom_name: Some(name.into()),
            custom_specific_cutting_energy: Some(specific_cutting_energy_w_s_mm3),
            custom_specific_cutting_force: Some(specific_cutting_force_n_mm2),
            custom_min_chip_thickness_mm: Some(min_chip_thickness_mm),
        }
    }

    /// Returns `true` when this selection uses the `"custom"` profile ID.
    pub fn is_custom(&self) -> bool {
        self.material_id
            .trim()
            .eq_ignore_ascii_case(CUSTOM_WORKPIECE_MATERIAL_ID)
    }
}

/// Returns all 13 read-only built-in workpiece material profiles in deterministic canonical order.
#[allow(clippy::too_many_lines)]
pub fn builtin_workpiece_materials() -> Vec<WorkpieceMaterialProfile> {
    vec![
        WorkpieceMaterialProfile {
            id: ALUMINUM_6061_T6_ID.to_string(),
            name: "Aluminum 6061-T6".to_string(),
            category: MaterialCategory::Aluminum,
            notes: "General-purpose machinable aluminum alloy; clean chip formation with air blast or mist.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.75,
            specific_cutting_force_n_mm2: 750.0,
            radial_force_ratio: 0.40,
            min_chip_thickness_mm: 0.008,
            max_recommended_chipload_factor: 0.012,
            recommended_sfm_range_m_min: (120.0, 350.0),
            gummy_chip_weld_risk: true,
            preferred_coolant: CoolantMode::AirBlast,
            preset_match_keywords: &["6061", "aluminum", "aluminium", "alu"],
        },
        WorkpieceMaterialProfile {
            id: ALUMINUM_6063_T5_ID.to_string(),
            name: "Aluminum 6063-T5 Extrusion".to_string(),
            category: MaterialCategory::Aluminum,
            notes: "Architectural extrusion alloy; softer and gummier than 6061-T6 with high dry chip-welding risk. Prefer polished 1FL O-flute cutters, air blast/mist, and light interrupted-cut engagement.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.85,
            specific_cutting_force_n_mm2: 850.0,
            radial_force_ratio: 0.50,
            min_chip_thickness_mm: 0.010,
            max_recommended_chipload_factor: 0.010,
            recommended_sfm_range_m_min: (90.0, 260.0),
            gummy_chip_weld_risk: true,
            preferred_coolant: CoolantMode::AirBlast,
            preset_match_keywords: &["6063", "extrusion", "aluminum", "aluminium", "alu"],
        },
        WorkpieceMaterialProfile {
            id: ALUMINUM_7075_T6_ID.to_string(),
            name: "Aluminum 7075-T6".to_string(),
            category: MaterialCategory::Aluminum,
            notes: "High-strength aerospace aluminum; crisper chip breaking than 6061 with higher cutting forces.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.90,
            specific_cutting_force_n_mm2: 900.0,
            radial_force_ratio: 0.38,
            min_chip_thickness_mm: 0.007,
            max_recommended_chipload_factor: 0.012,
            recommended_sfm_range_m_min: (110.0, 320.0),
            gummy_chip_weld_risk: false,
            preferred_coolant: CoolantMode::Mist,
            preset_match_keywords: &["7075", "6061", "aluminum", "aluminium", "alu"],
        },
        WorkpieceMaterialProfile {
            id: BRASS_C360_ID.to_string(),
            name: "Brass C360 (Free-Machining)".to_string(),
            category: MaterialCategory::NonFerrousMetal,
            notes: "Free-machining leaded brass; short crisp chips and low welding risk, watch for grab on high-rake cutters.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.95,
            specific_cutting_force_n_mm2: 950.0,
            radial_force_ratio: 0.35,
            min_chip_thickness_mm: 0.006,
            max_recommended_chipload_factor: 0.012,
            recommended_sfm_range_m_min: (80.0, 220.0),
            gummy_chip_weld_risk: false,
            preferred_coolant: CoolantMode::AirBlast,
            preset_match_keywords: &["brass", "c360", "bronze", "copper"],
        },
        WorkpieceMaterialProfile {
            id: ACETAL_DELRIN_ID.to_string(),
            name: "Acetal / Delrin (POM)".to_string(),
            category: MaterialCategory::Plastic,
            notes: "Rigid low-friction engineering thermoplastic; machines cleanly with sharp O-flute cutters and air blast.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.25,
            specific_cutting_force_n_mm2: 250.0,
            radial_force_ratio: 0.35,
            min_chip_thickness_mm: 0.012,
            max_recommended_chipload_factor: 0.020,
            recommended_sfm_range_m_min: (120.0, 350.0),
            gummy_chip_weld_risk: false,
            preferred_coolant: CoolantMode::AirBlast,
            preset_match_keywords: &["delrin", "acetal", "pom", "plastic"],
        },
        WorkpieceMaterialProfile {
            id: ACRYLIC_PMMA_ID.to_string(),
            name: "Acrylic (PMMA)".to_string(),
            category: MaterialCategory::Plastic,
            notes: "Thermoplastic prone to melting and recutting chips when chipload is too thin; keep chip thickness above h_min with air blast.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.30,
            specific_cutting_force_n_mm2: 300.0,
            radial_force_ratio: 0.42,
            min_chip_thickness_mm: 0.015,
            max_recommended_chipload_factor: 0.020,
            recommended_sfm_range_m_min: (100.0, 300.0),
            gummy_chip_weld_risk: true,
            preferred_coolant: CoolantMode::AirBlast,
            preset_match_keywords: &["acrylic", "pmma", "plexiglass", "plastic"],
        },
        WorkpieceMaterialProfile {
            id: HDPE_PLASTIC_ID.to_string(),
            name: "HDPE / Engineering Plastic".to_string(),
            category: MaterialCategory::Plastic,
            notes: "Ductile thermoplastic prone to stringy chips and flute wrapping at thin chiploads; use 1FL O-flute with air blast.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.22,
            specific_cutting_force_n_mm2: 220.0,
            radial_force_ratio: 0.45,
            min_chip_thickness_mm: 0.015,
            max_recommended_chipload_factor: 0.025,
            recommended_sfm_range_m_min: (120.0, 360.0),
            gummy_chip_weld_risk: true,
            preferred_coolant: CoolantMode::AirBlast,
            preset_match_keywords: &["hdpe", "uhmw", "polyethylene", "plastic", "acetal"],
        },
        WorkpieceMaterialProfile {
            id: MACHINABLE_WAX_ID.to_string(),
            name: "Machinable Wax".to_string(),
            category: MaterialCategory::Plastic,
            notes: "Low-force prototyping and jewelry wax; keep chipload brisk with air blast to prevent re-melting and flute packing.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.08,
            specific_cutting_force_n_mm2: 80.0,
            radial_force_ratio: 0.30,
            min_chip_thickness_mm: 0.015,
            max_recommended_chipload_factor: 0.035,
            recommended_sfm_range_m_min: (150.0, 450.0),
            gummy_chip_weld_risk: true,
            preferred_coolant: CoolantMode::AirBlast,
            preset_match_keywords: &["wax", "machinable wax", "ferris"],
        },
        WorkpieceMaterialProfile {
            id: HARDWOOD_PLYWOOD_ID.to_string(),
            name: "Hardwood / Baltic Birch Plywood".to_string(),
            category: MaterialCategory::Wood,
            notes: "Hardwood and Baltic birch plywood; cut dry with dust extraction and keep chipload brisk to prevent scorching.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.15,
            specific_cutting_force_n_mm2: 150.0,
            radial_force_ratio: 0.35,
            min_chip_thickness_mm: 0.015,
            max_recommended_chipload_factor: 0.030,
            recommended_sfm_range_m_min: (150.0, 450.0),
            gummy_chip_weld_risk: false,
            preferred_coolant: CoolantMode::Disabled,
            preset_match_keywords: &["plywood", "birch", "hardwood", "wood"],
        },
        WorkpieceMaterialProfile {
            id: MDF_ID.to_string(),
            name: "MDF / Softwood".to_string(),
            category: MaterialCategory::Wood,
            notes: "Medium-density fiberboard and softwoods; low cutting force, cut dry with dust extraction.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.12,
            specific_cutting_force_n_mm2: 120.0,
            radial_force_ratio: 0.35,
            min_chip_thickness_mm: 0.018,
            max_recommended_chipload_factor: 0.035,
            recommended_sfm_range_m_min: (180.0, 500.0),
            gummy_chip_weld_risk: false,
            preferred_coolant: CoolantMode::Disabled,
            preset_match_keywords: &["mdf", "softwood", "wood", "plywood", "hardwood"],
        },
        WorkpieceMaterialProfile {
            id: G10_CARBON_FIBER_ID.to_string(),
            name: "G10 / FR4 / Carbon Fiber".to_string(),
            category: MaterialCategory::Composite,
            notes: "Abrasive thermoset composites and FR4 PCB; prefer diamond-cut/corn bits with vacuum dust extraction.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.55,
            specific_cutting_force_n_mm2: 550.0,
            radial_force_ratio: 0.45,
            min_chip_thickness_mm: 0.008,
            max_recommended_chipload_factor: 0.015,
            recommended_sfm_range_m_min: (60.0, 180.0),
            gummy_chip_weld_risk: false,
            preferred_coolant: CoolantMode::Disabled,
            preset_match_keywords: &["carbon", "cfrp", "fr4", "g10", "pcb", "composite"],
        },
        WorkpieceMaterialProfile {
            id: EPOXY_TOOLING_BOARD_ID.to_string(),
            name: "Epoxy / Tooling Board".to_string(),
            category: MaterialCategory::Composite,
            notes: "Machinable urethane and epoxy tooling board (Renshape, ButterBoard); low cutting force, machine dry with dust extraction.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.20,
            specific_cutting_force_n_mm2: 200.0,
            radial_force_ratio: 0.35,
            min_chip_thickness_mm: 0.012,
            max_recommended_chipload_factor: 0.025,
            recommended_sfm_range_m_min: (140.0, 420.0),
            gummy_chip_weld_risk: false,
            preferred_coolant: CoolantMode::Disabled,
            preset_match_keywords: &[
                "tooling board",
                "epoxy board",
                "epoxy",
                "renshape",
                "butterboard",
            ],
        },
        WorkpieceMaterialProfile {
            id: MILD_STEEL_1018_ID.to_string(),
            name: "Mild Steel 1018".to_string(),
            category: MaterialCategory::Steel,
            notes: "Low-carbon mild steel; high cutting forces requiring rigid machines, coated carbide, and flood/mist cooling.".to_string(),
            specific_cutting_energy_w_s_mm3: 2.60,
            specific_cutting_force_n_mm2: 2600.0,
            radial_force_ratio: 0.50,
            min_chip_thickness_mm: 0.008,
            max_recommended_chipload_factor: 0.008,
            recommended_sfm_range_m_min: (50.0, 140.0),
            gummy_chip_weld_risk: false,
            preferred_coolant: CoolantMode::Flood,
            preset_match_keywords: &["1018", "mild steel", "steel"],
        },
    ]
}

/// Looks up a read-only built-in [`WorkpieceMaterialProfile`] by its canonical ID (case-insensitive).
pub fn builtin_workpiece_material_by_id(id: &str) -> Option<WorkpieceMaterialProfile> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return None;
    }
    builtin_workpiece_materials()
        .into_iter()
        .find(|m| m.id.eq_ignore_ascii_case(trimmed))
}

fn builtin_material_category_by_id(id: &str) -> Option<MaterialCategory> {
    let trimmed = id.trim();
    if trimmed.eq_ignore_ascii_case(ALUMINUM_6061_T6_ID)
        || trimmed.eq_ignore_ascii_case(ALUMINUM_6063_T5_ID)
        || trimmed.eq_ignore_ascii_case(ALUMINUM_7075_T6_ID)
    {
        Some(MaterialCategory::Aluminum)
    } else if trimmed.eq_ignore_ascii_case(BRASS_C360_ID) {
        Some(MaterialCategory::NonFerrousMetal)
    } else if trimmed.eq_ignore_ascii_case(ACETAL_DELRIN_ID)
        || trimmed.eq_ignore_ascii_case(ACRYLIC_PMMA_ID)
        || trimmed.eq_ignore_ascii_case(HDPE_PLASTIC_ID)
        || trimmed.eq_ignore_ascii_case(MACHINABLE_WAX_ID)
    {
        Some(MaterialCategory::Plastic)
    } else if trimmed.eq_ignore_ascii_case(HARDWOOD_PLYWOOD_ID)
        || trimmed.eq_ignore_ascii_case(MDF_ID)
    {
        Some(MaterialCategory::Wood)
    } else if trimmed.eq_ignore_ascii_case(G10_CARBON_FIBER_ID)
        || trimmed.eq_ignore_ascii_case(EPOXY_TOOLING_BOARD_ID)
    {
        Some(MaterialCategory::Composite)
    } else if trimmed.eq_ignore_ascii_case(MILD_STEEL_1018_ID) {
        Some(MaterialCategory::Steel)
    } else {
        None
    }
}

fn default_material_profile() -> WorkpieceMaterialProfile {
    let mut builtins = builtin_workpiece_materials();
    if let Some(pos) = builtins
        .iter()
        .position(|m| m.id == DEFAULT_WORKPIECE_MATERIAL_ID)
    {
        builtins.swap_remove(pos)
    } else {
        WorkpieceMaterialProfile {
            id: ALUMINUM_6061_T6_ID.to_string(),
            name: "Aluminum 6061-T6".to_string(),
            category: MaterialCategory::Aluminum,
            notes: "General-purpose machinable aluminum alloy.".to_string(),
            specific_cutting_energy_w_s_mm3: 0.75,
            specific_cutting_force_n_mm2: 750.0,
            radial_force_ratio: 0.40,
            min_chip_thickness_mm: 0.008,
            max_recommended_chipload_factor: 0.012,
            recommended_sfm_range_m_min: (120.0, 350.0),
            gummy_chip_weld_risk: true,
            preferred_coolant: CoolantMode::AirBlast,
            preset_match_keywords: &["6061", "aluminum", "aluminium", "alu"],
        }
    }
}

/// Resolves an optional [`ProjectMaterialSelection`] into an effective [`WorkpieceMaterialProfile`].
///
/// - `None` resolves to `aluminum-6061-t6` (backward-compatible default).
/// - `"custom"` resolves to a [`MaterialCategory::Custom`] profile seeded from default aluminum
///   physics and overridden by any finite positive custom fields.
/// - Unknown IDs fall back gracefully to `aluminum-6061-t6` (never panicking).
pub fn resolve_workpiece_material(
    sel: Option<&ProjectMaterialSelection>,
) -> WorkpieceMaterialProfile {
    let Some(sel) = sel else {
        return default_material_profile();
    };

    let trimmed_id = sel.material_id.trim();
    let mut profile = if trimmed_id.eq_ignore_ascii_case(CUSTOM_WORKPIECE_MATERIAL_ID) {
        let base = default_material_profile();
        WorkpieceMaterialProfile {
            id: CUSTOM_WORKPIECE_MATERIAL_ID.to_string(),
            name: "Custom Material".to_string(),
            category: MaterialCategory::Custom,
            notes: "User-defined custom workpiece material physics overrides.".to_string(),
            preset_match_keywords: &[],
            ..base
        }
    } else {
        builtin_workpiece_material_by_id(trimmed_id).unwrap_or_else(default_material_profile)
    };

    if let Some(custom_name) = sel.custom_name.as_deref() {
        let trimmed = custom_name.trim();
        if !trimmed.is_empty() {
            profile.name = trimmed.to_string();
        }
    }
    if let Some(us) = sel.custom_specific_cutting_energy
        && us.is_finite()
        && us > 0.0
    {
        profile.specific_cutting_energy_w_s_mm3 = us;
    }
    if let Some(kc) = sel.custom_specific_cutting_force
        && kc.is_finite()
        && kc > 0.0
    {
        profile.specific_cutting_force_n_mm2 = kc;
    }
    if let Some(hmin) = sel.custom_min_chip_thickness_mm
        && hmin.is_finite()
        && hmin > 0.0
    {
        profile.min_chip_thickness_mm = hmin;
    }

    profile
}

/// Structured classification of how closely a [`CuttingPreset`] matches a target
/// [`WorkpieceMaterialProfile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetMatchQuality {
    /// Explicit `material_id` match, exact material-name match, or specific alloy/material keyword match.
    Exact,
    /// Same [`MaterialCategory`] or broad material-family fallback (e.g., 6061 preset for 7075).
    FamilyFallback,
    /// No material overlap (`score == 0`); preset belongs to an unrelated material family.
    Mismatch,
}

/// Result of matching a [`Tool`]'s [`CuttingPreset`]s against a target [`WorkpieceMaterialProfile`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetMatchResult<'a> {
    pub preset: &'a CuttingPreset,
    pub quality: PresetMatchQuality,
    pub score: u32,
}

const EXACT_MATCH_SCORE_THRESHOLD: u32 = 500;

const fn quality_from_score(score: u32) -> PresetMatchQuality {
    if score >= EXACT_MATCH_SCORE_THRESHOLD {
        PresetMatchQuality::Exact
    } else if score > 0 {
        PresetMatchQuality::FamilyFallback
    } else {
        PresetMatchQuality::Mismatch
    }
}

fn specific_keyword_count(material_id: &str) -> usize {
    match material_id {
        ALUMINUM_6061_T6_ID | ALUMINUM_7075_T6_ID => 1,
        ALUMINUM_6063_T5_ID | BRASS_C360_ID | MDF_ID | MILD_STEEL_1018_ID => 2,
        ACETAL_DELRIN_ID | ACRYLIC_PMMA_ID | HDPE_PLASTIC_ID | MACHINABLE_WAX_ID
        | HARDWOOD_PLYWOOD_ID => 3,
        G10_CARBON_FIBER_ID | EPOXY_TOOLING_BOARD_ID => 5,
        _ => 1,
    }
}

fn starts_with_word_boundary(haystack: &str, prefix: &str) -> bool {
    if !haystack.starts_with(prefix) {
        return false;
    }
    match haystack.as_bytes().get(prefix.len()) {
        None => true,
        Some(&b) => !b.is_ascii_alphanumeric(),
    }
}

fn score_preset_against_material(
    preset: &CuttingPreset,
    material: &WorkpieceMaterialProfile,
) -> u32 {
    let m_id = material.id.trim().to_ascii_lowercase();

    // Tier 0: Explicit canonical `material_id` match
    let mut explicit_builtin_category: Option<MaterialCategory> = None;
    if let Some(raw_pid) = preset.material_id.as_deref() {
        let p_mid = raw_pid.trim();
        if !p_mid.is_empty() {
            if !m_id.is_empty() && p_mid.eq_ignore_ascii_case(&m_id) {
                return 1500;
            }
            if let Some(p_cat) = builtin_material_category_by_id(p_mid)
                && material.category != MaterialCategory::Custom
            {
                if p_cat != material.category {
                    return 0;
                }
                explicit_builtin_category = Some(p_cat);
            }
        }
    }

    let p_mat = preset.material.trim().to_ascii_lowercase();
    let p_name = preset.name.trim().to_ascii_lowercase();
    let p_id = preset.id.trim().to_ascii_lowercase();
    let m_name = material.name.trim().to_ascii_lowercase();

    let mut score = if explicit_builtin_category.is_some() {
        250u32
    } else {
        0u32
    };

    let specific_count = specific_keyword_count(&m_id).min(material.preset_match_keywords.len());
    let fallback_keywords = &material.preset_match_keywords[specific_count..];

    // Tier 1: Exact ID / exact material name / strong name containment
    if explicit_builtin_category.is_none() {
        let is_broad_family_label = fallback_keywords.contains(&p_mat.as_str());
        if (!m_id.is_empty() && p_id == m_id)
            || (!m_name.is_empty() && (p_mat == m_name || p_name == m_name))
        {
            score = score.max(1200);
        } else if !p_mat.is_empty()
            && p_mat.len() >= 4
            && !is_broad_family_label
            && (starts_with_word_boundary(&m_name, &p_mat) || p_mat.contains(&m_name))
        {
            score = score.max(1000);
        } else if !m_name.is_empty() && p_name.contains(&m_name) {
            score = score.max(950);
        }
    }

    // Tier 2: Ordered material keyword specificity match
    // Specific primary keywords yield `>= 500` (`Exact`); broader family keywords yield `< 500` (`FamilyFallback`).
    let mut best_kw = 0u32;
    for (kw_idx, &kw) in material.preset_match_keywords.iter().enumerate() {
        let kw_score = if kw_idx < specific_count {
            if explicit_builtin_category.is_some() {
                0
            } else {
                let base = 600u32.saturating_sub((kw_idx as u32) * 20).max(500);
                if p_mat.contains(kw) {
                    base + 60
                } else if p_name.contains(kw) {
                    base + 30
                } else if p_id.contains(kw) {
                    base
                } else {
                    0
                }
            }
        } else {
            let fb_idx = (kw_idx - specific_count) as u32;
            let base = 380u32.saturating_sub(fb_idx * 40).max(120);
            if p_mat.contains(kw) {
                base + 40
            } else if p_name.contains(kw) {
                base + 20
            } else if p_id.contains(kw) {
                base
            } else {
                0
            }
        };
        best_kw = best_kw.max(kw_score);
    }
    if material.category == MaterialCategory::Custom {
        for tok in m_name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| t.len() >= 3 && *t != "custom" && *t != "material")
        {
            let kw_score = if p_mat.contains(tok) {
                560
            } else if p_name.contains(tok) {
                530
            } else if p_id.contains(tok) {
                500
            } else {
                0
            };
            best_kw = best_kw.max(kw_score);
        }
    }
    score = score.max(best_kw);

    // Tier 3: Category fallback tokens (`40..=80` → `FamilyFallback`)
    if score == 0 {
        for &tok in material.category.fallback_tokens() {
            if p_mat.contains(tok) {
                score = score.max(80);
            } else if p_name.contains(tok) {
                score = score.max(60);
            } else if p_id.contains(tok) {
                score = score.max(40);
            }
        }
    }

    score
}

/// Evaluates how closely `preset` matches `material`.
pub fn evaluate_preset_match(
    preset: &CuttingPreset,
    material: &WorkpieceMaterialProfile,
) -> PresetMatchQuality {
    quality_from_score(score_preset_against_material(preset, material))
}

/// Infers a canonical built-in workpiece material ID for `preset` when unambiguous.
///
/// - Returns `Some(canonical_id)` when `preset.material_id` already names a valid built-in profile.
/// - Otherwise scores `preset` against every built-in profile and returns `Some(id)` when exactly
///   one built-in profile achieves a strong exact/specific match (`score >= 500`).
/// - Returns `None` for generic, multi-material, or custom labels.
pub fn infer_material_id_for_preset(preset: &CuttingPreset) -> Option<String> {
    if let Some(raw_id) = preset.material_id.as_deref() {
        let trimmed = raw_id.trim();
        if !trimmed.is_empty() {
            if trimmed.eq_ignore_ascii_case(CUSTOM_WORKPIECE_MATERIAL_ID) {
                return None;
            }
            if let Some(profile) = builtin_workpiece_material_by_id(trimmed) {
                return Some(profile.id);
            }
        }
    }

    let mut exact_match: Option<String> = None;
    for material in builtin_workpiece_materials() {
        let score = score_preset_against_material(preset, &material);
        if score >= EXACT_MATCH_SCORE_THRESHOLD {
            if exact_match.is_some() {
                return None;
            }
            exact_match = Some(material.id);
        }
    }
    exact_match
}

/// Deterministically selects the best matching [`CuttingPreset`] on `tool` for `material`
/// along with its structured [`PresetMatchQuality`] and raw score.
///
/// Precedence:
/// 1. Explicit canonical `material_id` match (`1500` → `Exact`)
/// 2. Exact ID / material-name match (`950..=1200` → `Exact`)
/// 3. Specific material keyword match (`500..=660` → `Exact`)
/// 4. Same-category / broad family fallback match (`1..500` → `FamilyFallback`)
/// 5. First preset (`tool.presets.first()`) reported honestly as `Mismatch` (`score == 0`)
pub fn match_best_preset_with_quality<'a>(
    tool: &'a Tool,
    material: &WorkpieceMaterialProfile,
) -> Option<PresetMatchResult<'a>> {
    let mut best: Option<(u32, usize, &'a CuttingPreset)> = None;
    for (idx, preset) in tool.presets.iter().enumerate() {
        let s = score_preset_against_material(preset, material);
        let replace = match best {
            None => true,
            Some((best_s, best_idx, _)) => s > best_s || (s == best_s && idx < best_idx),
        };
        if replace {
            best = Some((s, idx, preset));
        }
    }
    best.map(|(score, _, preset)| PresetMatchResult {
        preset,
        quality: quality_from_score(score),
        score,
    })
}

/// Deterministically selects the best matching [`CuttingPreset`] on `tool` for `material`.
///
/// Precedence:
/// 1. Explicit canonical `material_id` match
/// 2. Exact ID / material-name match
/// 3. Specific material keyword match (e.g., `"6063"` beats generic `"aluminum"`)
/// 4. Category-level fallback match
/// 5. First preset (`tool.presets.first()`) when no preset matches
pub fn match_best_preset_for_material<'a>(
    tool: &'a Tool,
    material: &WorkpieceMaterialProfile,
) -> Option<&'a CuttingPreset> {
    match_best_preset_with_quality(tool, material).map(|r| r.preset)
}

/// Deterministically synthesizes a physics-safe [`CuttingPreset`] baseline for any `(tool, material)`
/// pair bounded by an optional active machine spindle ceiling (`machine_max_rpm`).
///
/// Guarantees:
/// - `spindle_rpm` is clamped to `[min(1_000, max_rpm), max_rpm]` (default ceiling `24_000 RPM`),
///   with `surface_speed_m_min` recomputed from the clamped RPM so `RPM ↔ Vc` stays exact.
/// - `chipload_mm_tooth` targets a conservative operating fraction of
///   `material.max_recommended_chipload_factor` scaled by cutter geometry and `L/D` stickout
///   derating, floored safely above `material.min_chip_thickness_mm * 1.35` (and accounting for
///   radial chip thinning at `default_stepover_mm`) to avoid rubbing/chip-welding warnings.
/// - `default_stepdown_mm` (`ap`) and `default_stepover_mm` (`ae`) scale with
///   `material.specific_cutting_force_n_mm2` (`K_c`), stickout `L/D`, flute length, and cutter type.
/// - `lead_feed_mm_min`, `ramp_feed_mm_min`, and `plunge_feed_mm_min` are finite, positive, and
///   `<= cutting_feed_mm_min`.
pub fn derive_preset_for_material(
    tool: &Tool,
    material: &WorkpieceMaterialProfile,
    machine_max_rpm: Option<f64>,
) -> CuttingPreset {
    let raw_d = tool.geometry.cutting_diameter_mm();
    let d = if raw_d.is_finite() && raw_d > 1e-4 {
        raw_d
    } else {
        1.0
    };
    let flutes = tool.geometry.flutes().max(1);
    let raw_flute_len = tool.geometry.flute_length_mm();
    let flute_len = if raw_flute_len.is_finite() && raw_flute_len > 1e-4 {
        raw_flute_len
    } else {
        2.0 * d
    };
    let stickout = if tool.stickout_length_mm.is_finite() && tool.stickout_length_mm > 1e-4 {
        tool.stickout_length_mm
    } else {
        flute_len
    };

    // Structural diameter governing bending stiffness (relieved neck when present, or
    // tapered core average for tapered ball endmills)
    let stiff_d = match tool.geometry {
        CutterGeometry::ThreadMill {
            neck_diameter_mm, ..
        }
        | CutterGeometry::LollipopEndmill {
            neck_diameter_mm, ..
        }
        | CutterGeometry::SlotMill {
            neck_diameter_mm, ..
        }
        | CutterGeometry::DovetailCutter {
            neck_diameter_mm, ..
        } if neck_diameter_mm.is_finite() && neck_diameter_mm > 1e-4 => neck_diameter_mm.min(d),
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            shank_diameter_mm,
            ..
        } => {
            let top_d = CutterGeometry::tapered_ball_top_diameter_mm(
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
            );
            (0.5 * (tip_diameter_mm + top_d)).max(d)
        }
        _ => d,
    };
    let ld_ratio = (stickout / stiff_d).max(1.0);

    // 1. Surface speed (`Vc`) at conservative 45% operating point, scaled by cutter type
    let (raw_lo, raw_hi) = material.recommended_sfm_range_m_min;
    let vc_lo = if raw_lo.is_finite() && raw_lo > 0.0 {
        raw_lo
    } else {
        80.0
    };
    let vc_hi = if raw_hi.is_finite() && raw_hi >= vc_lo {
        raw_hi
    } else {
        vc_lo
    };
    let base_vc = vc_lo + 0.45 * (vc_hi - vc_lo);
    let vc_factor = match tool.geometry {
        CutterGeometry::FlatEndmill { .. } | CutterGeometry::BullNoseEndmill { .. } => 1.0,
        CutterGeometry::FaceMill { .. } => 1.1,
        CutterGeometry::BallEndmill { .. } => 0.90,
        CutterGeometry::TaperedBallEndmill { .. } => 0.85,
        CutterGeometry::ChamferMill { .. } => 0.75,
        CutterGeometry::LollipopEndmill { .. }
        | CutterGeometry::SlotMill { .. }
        | CutterGeometry::DovetailCutter { .. } => 0.70,
        CutterGeometry::ThreadMill { .. } => 0.65,
        CutterGeometry::TwistDrill { .. } => 0.45,
    };
    let target_vc = (base_vc * vc_factor).max(1.0);

    // 2. Spindle RPM clamped to active machine envelope with exact `RPM ↔ Vc` recomputation
    let max_rpm = machine_max_rpm
        .filter(|r| r.is_finite() && *r > 0.0)
        .unwrap_or(24_000.0);
    let min_rpm = 1_000.0_f64.min(max_rpm);
    let raw_rpm = rpm_from_surface_speed(target_vc, d).unwrap_or(10_000.0);
    let rpm = raw_rpm.clamp(min_rpm, max_rpm);
    let actual_vc = surface_speed_from_rpm(rpm, d).unwrap_or(target_vc);

    // 3. Axial & radial engagement (`ap`, `ae`) scaled by `K_c`, stickout `L/D`, and cutter type
    let kc = if material.specific_cutting_force_n_mm2.is_finite()
        && material.specific_cutting_force_n_mm2 > 1.0
    {
        material.specific_cutting_force_n_mm2
    } else {
        750.0
    };
    let kc_scale = (750.0 / kc).sqrt().clamp(0.35, 1.80);
    let ap_ld_scale = if ld_ratio > 4.0 {
        (4.0 / ld_ratio).powf(1.25).clamp(0.25, 1.0)
    } else {
        1.0
    };

    let (ap, ae, optimal_load_mm) = match tool.geometry {
        CutterGeometry::FlatEndmill { .. } | CutterGeometry::BullNoseEndmill { .. } => {
            let ap_lo = (0.10_f64).min(flute_len);
            let ap_hi = (0.85 * flute_len).min(1.25 * d).max(ap_lo);
            let ap = (0.40 * d * kc_scale * ap_ld_scale).clamp(ap_lo, ap_hi);
            let ae = (0.35 * d * kc_scale.min(1.25)).clamp(0.20 * d, 0.50 * d);
            let opt = (0.20 * d * kc_scale.clamp(0.60, 1.25)).clamp(0.10 * d, 0.28 * d);
            (ap, ae, Some(opt))
        }
        CutterGeometry::BallEndmill { .. } => {
            let ap_lo = (0.05_f64).min(flute_len);
            let ap_hi = (0.50 * d).min(0.85 * flute_len).max(ap_lo);
            let ap = (0.25 * d * kc_scale * ap_ld_scale).clamp(ap_lo, ap_hi);
            let ae = (0.15 * d * kc_scale.clamp(0.65, 1.35)).clamp(0.08 * d, 0.25 * d);
            (ap, ae, None)
        }
        CutterGeometry::TaperedBallEndmill { .. } => {
            let ap_lo = (0.05_f64).min(flute_len);
            let ap_hi = (0.60 * d).min(0.85 * flute_len).max(ap_lo);
            let ap = (0.30 * d * kc_scale * ap_ld_scale).clamp(ap_lo, ap_hi);
            let ae = (0.14 * d * kc_scale.clamp(0.65, 1.35)).clamp(0.06 * d, 0.22 * d);
            (ap, ae, None)
        }
        CutterGeometry::ChamferMill { .. } => {
            let ap_lo = (0.05_f64).min(flute_len);
            let ap_hi = (0.45 * d).min(0.80 * flute_len).max(ap_lo);
            let ap = (0.18 * d * kc_scale * ap_ld_scale).clamp(ap_lo, ap_hi);
            let ae = (0.10 * d * kc_scale.clamp(0.60, 1.40)).clamp(0.05 * d, 0.25 * d);
            (ap, ae, None)
        }
        CutterGeometry::TwistDrill { .. } => {
            let ap_lo = (0.25 * d).min(flute_len);
            let ap_hi = flute_len.max(ap_lo);
            let ap = (0.75 * d * kc_scale.clamp(0.45, 1.50)).clamp(ap_lo, ap_hi);
            (ap, d, None)
        }
        CutterGeometry::FaceMill { .. } => {
            let ap_lo = (0.20_f64).min(flute_len);
            let ap_hi = (2.5 * kc_scale.min(1.5)).min(0.50 * flute_len).max(ap_lo);
            let ap = (0.04 * d * kc_scale).clamp(ap_lo, ap_hi);
            let ae = (0.65 * d * kc_scale.clamp(0.75, 1.15)).clamp(0.45 * d, 0.75 * d);
            (ap, ae, None)
        }
        CutterGeometry::ThreadMill { pitch_mm, .. } => {
            let pitch = if pitch_mm.is_finite() && pitch_mm > 0.05 {
                pitch_mm
            } else {
                1.0
            };
            let ap = pitch.clamp(0.20_f64.min(pitch), flute_len.max(pitch));
            let ae_hi = (0.35 * d).max(0.05);
            let ae = (0.45 * pitch * kc_scale.clamp(0.50, 1.30)).clamp(0.05_f64.min(ae_hi), ae_hi);
            (ap, ae, None)
        }
        CutterGeometry::LollipopEndmill { .. } => {
            let ap_lo = (0.05_f64).min(flute_len);
            let ap_hi = (0.30 * d).min(0.50 * flute_len).max(ap_lo);
            let ap = (0.12 * d * kc_scale * ap_ld_scale).clamp(ap_lo, ap_hi);
            let ae = (0.08 * d * kc_scale.clamp(0.55, 1.30)).clamp(0.04 * d, 0.20 * d);
            (ap, ae, None)
        }
        CutterGeometry::SlotMill {
            cutting_thickness_mm,
            ..
        } => {
            let h = if cutting_thickness_mm.is_finite() && cutting_thickness_mm > 0.05 {
                cutting_thickness_mm
            } else {
                flute_len
            };
            let ae = (0.10 * d * kc_scale * ap_ld_scale).clamp(0.03 * d, 0.22 * d);
            (h, ae, None)
        }
        CutterGeometry::DovetailCutter {
            cutting_height_mm, ..
        } => {
            let h = if cutting_height_mm.is_finite() && cutting_height_mm > 0.05 {
                cutting_height_mm
            } else {
                flute_len
            };
            let ae = (0.08 * d * kc_scale * ap_ld_scale).clamp(0.03 * d, 0.18 * d);
            (h, ae, None)
        }
    };

    // 4. Safe chipload (`fz`) with `L/D` stickout derating and anti-rubbing chip-thinning floor
    let max_factor = if material.max_recommended_chipload_factor.is_finite()
        && material.max_recommended_chipload_factor > 0.0
    {
        material.max_recommended_chipload_factor
    } else {
        0.010
    };
    let h_min =
        if material.min_chip_thickness_mm.is_finite() && material.min_chip_thickness_mm > 0.0 {
            material.min_chip_thickness_mm
        } else {
            0.008
        };
    let fz_d = match tool.geometry {
        CutterGeometry::FaceMill { .. } => d.min(16.0),
        CutterGeometry::ThreadMill { .. }
        | CutterGeometry::LollipopEndmill { .. }
        | CutterGeometry::SlotMill { .. }
        | CutterGeometry::DovetailCutter { .. } => stiff_d.min(25.0),
        _ => d.min(25.0),
    };
    let fz_cutter_factor = match tool.geometry {
        CutterGeometry::FlatEndmill { .. } | CutterGeometry::BullNoseEndmill { .. } => 1.0,
        CutterGeometry::FaceMill { .. } => 0.90,
        CutterGeometry::BallEndmill { .. } => 0.85,
        CutterGeometry::TaperedBallEndmill { .. } => 0.82,
        CutterGeometry::ChamferMill { .. }
        | CutterGeometry::LollipopEndmill { .. }
        | CutterGeometry::SlotMill { .. }
        | CutterGeometry::DovetailCutter { .. } => 0.80,
        CutterGeometry::TwistDrill { .. } | CutterGeometry::ThreadMill { .. } => 0.75,
    };
    let ld_derate = if ld_ratio > 4.0 {
        (4.0 / ld_ratio).clamp(0.35, 1.0)
    } else {
        1.0
    };
    let nominal_fz = fz_d * max_factor * 0.60 * fz_cutter_factor * ld_derate;

    let floor_fz = h_min * 1.35;
    let ae_ratio = (ae / d).clamp(0.02, 0.5);
    let thinning = if ae < 0.5 * d {
        (2.0 * (ae_ratio * (1.0 - ae_ratio)).sqrt()).clamp(0.35, 1.0)
    } else {
        1.0
    };
    let thinning_floor_fz = (h_min * 1.15) / thinning;
    let max_safe_fz = d * max_factor;
    let effective_floor = if thinning_floor_fz <= max_safe_fz * 1.05 {
        floor_fz.max(thinning_floor_fz)
    } else {
        floor_fz.max(max_safe_fz.min(thinning_floor_fz))
    };
    let fz = nominal_fz.max(effective_floor).max(1e-4);

    let cutting_feed = feed_from_chipload(rpm, flutes, fz).max(1.0);
    let lead_feed = (0.8 * cutting_feed).min(cutting_feed);
    let ramp_feed = (0.5 * cutting_feed).min(cutting_feed);
    let plunge_feed = match tool.geometry {
        CutterGeometry::TwistDrill { .. } => (0.5 * cutting_feed)
            .max(10.0_f64.min(cutting_feed))
            .min(cutting_feed),
        _ => (cutting_feed / 3.0)
            .max(10.0_f64.min(cutting_feed))
            .min(cutting_feed),
    };

    CuttingPreset {
        id: format!("derived_{}", material.id),
        name: format!("{} (Derived)", material.name),
        material: material.name.clone(),
        material_id: Some(material.id.clone()),
        spindle_rpm: rpm,
        surface_speed_m_min: actual_vc,
        cutting_feed_mm_min: cutting_feed,
        chipload_mm_tooth: fz,
        lead_feed_mm_min: lead_feed,
        ramp_feed_mm_min: ramp_feed,
        plunge_feed_mm_min: plunge_feed,
        default_stepdown_mm: ap,
        default_stepover_mm: ae,
        optimal_load_mm,
        coolant_override: Some(material.preferred_coolant),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn builtin_materials_have_valid_physics_deterministic_order_and_6063_profile() {
        let mats = builtin_workpiece_materials();
        assert_eq!(mats.len(), 13);

        let expected_ids = vec![
            ALUMINUM_6061_T6_ID,
            ALUMINUM_6063_T5_ID,
            ALUMINUM_7075_T6_ID,
            BRASS_C360_ID,
            ACETAL_DELRIN_ID,
            ACRYLIC_PMMA_ID,
            HDPE_PLASTIC_ID,
            MACHINABLE_WAX_ID,
            HARDWOOD_PLYWOOD_ID,
            MDF_ID,
            G10_CARBON_FIBER_ID,
            EPOXY_TOOLING_BOARD_ID,
            MILD_STEEL_1018_ID,
        ];
        let actual_ids: Vec<&str> = mats.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(actual_ids, expected_ids);

        let mut seen = BTreeSet::new();
        for m in &mats {
            assert!(seen.insert(m.id.as_str()), "duplicate material id {}", m.id);
            assert_eq!(
                builtin_material_category_by_id(&m.id),
                Some(m.category),
                "category lookup mismatch on {}",
                m.id
            );
            assert_eq!(
                builtin_workpiece_material_by_id(&m.id.to_ascii_uppercase()).map(|p| p.id),
                Some(m.id.clone())
            );
            assert!(!m.name.trim().is_empty());
            assert!(!m.notes.trim().is_empty());
            assert!(
                m.specific_cutting_energy_w_s_mm3.is_finite()
                    && m.specific_cutting_energy_w_s_mm3 > 0.0,
                "invalid u_s on {}",
                m.id
            );
            assert!(
                m.specific_cutting_force_n_mm2.is_finite() && m.specific_cutting_force_n_mm2 > 0.0,
                "invalid K_c on {}",
                m.id
            );
            assert!(
                m.radial_force_ratio.is_finite() && (0.20..=0.80).contains(&m.radial_force_ratio),
                "invalid k_r on {}",
                m.id
            );
            assert!(
                m.min_chip_thickness_mm.is_finite() && m.min_chip_thickness_mm > 0.0,
                "invalid h_min on {}",
                m.id
            );
            assert!(
                m.max_recommended_chipload_factor.is_finite()
                    && m.max_recommended_chipload_factor > 0.0,
                "invalid chipload factor on {}",
                m.id
            );
            let (vc_lo, vc_hi) = m.recommended_sfm_range_m_min;
            assert!(
                vc_lo.is_finite() && vc_hi.is_finite() && vc_lo > 0.0 && vc_lo < vc_hi,
                "invalid SFM range on {}",
                m.id
            );
            assert!(
                !m.preset_match_keywords.is_empty(),
                "keywords must be non-empty on {}",
                m.id
            );
        }

        // Verify Aluminum 6063-T5 Extrusion exact requirements
        let al6063 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
            ALUMINUM_6063_T5_ID,
        )));
        assert_eq!(al6063.id, ALUMINUM_6063_T5_ID);
        assert_eq!(al6063.name, "Aluminum 6063-T5 Extrusion");
        assert_eq!(al6063.category, MaterialCategory::Aluminum);
        assert!(al6063.gummy_chip_weld_risk);
        assert_eq!(al6063.preferred_coolant, CoolantMode::AirBlast);
        assert!((al6063.specific_cutting_energy_w_s_mm3 - 0.85).abs() < 1e-9);
        assert!((al6063.specific_cutting_force_n_mm2 - 850.0).abs() < 1e-9);
        assert!((al6063.min_chip_thickness_mm - 0.010).abs() < 1e-9);

        // Unspecified & unknown selections fall back safely to Aluminum 6061-T6
        assert_eq!(resolve_workpiece_material(None).id, ALUMINUM_6061_T6_ID);
        assert_eq!(
            resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin("nonexistent-xyz")))
                .id,
            ALUMINUM_6061_T6_ID
        );

        // Custom material applies overrides and rejects NaN/non-positive overrides safely
        let custom = resolve_workpiece_material(Some(&ProjectMaterialSelection::custom(
            "Shop 6063 Billet",
            0.88,
            880.0,
            0.011,
        )));
        assert_eq!(custom.id, CUSTOM_WORKPIECE_MATERIAL_ID);
        assert_eq!(custom.category, MaterialCategory::Custom);
        assert_eq!(custom.name, "Shop 6063 Billet");
        assert!((custom.specific_cutting_energy_w_s_mm3 - 0.88).abs() < 1e-9);
        assert!((custom.specific_cutting_force_n_mm2 - 880.0).abs() < 1e-9);
        assert!((custom.min_chip_thickness_mm - 0.011).abs() < 1e-9);

        let mut bad_custom = ProjectMaterialSelection::custom("", f64::NAN, -10.0, 0.0);
        let resolved_bad = resolve_workpiece_material(Some(&bad_custom));
        assert_eq!(resolved_bad.name, "Custom Material");
        assert!(resolved_bad.specific_cutting_energy_w_s_mm3 > 0.0);
        assert!(resolved_bad.specific_cutting_force_n_mm2 > 0.0);
        assert!(resolved_bad.min_chip_thickness_mm > 0.0);
        bad_custom.custom_name = Some("Valid Name".to_string());
        assert_eq!(
            resolve_workpiece_material(Some(&bad_custom)).name,
            "Valid Name"
        );
    }

    fn make_test_preset(id: &str, name: &str, material: &str) -> CuttingPreset {
        CuttingPreset::from_surface_speed(crate::feeds_speeds::SurfaceSpeedPresetSpec {
            id,
            name,
            material,
            diameter_mm: 6.0,
            flutes: 3,
            surface_speed_m_min: 200.0,
            chipload_mm_tooth: 0.03,
            default_stepdown_mm: 2.0,
            default_stepover_mm: 2.0,
            coolant_override: None,
        })
    }

    fn make_test_tool(presets: Vec<CuttingPreset>) -> Tool {
        Tool {
            id: crate::model::ToolId("test_tool".to_string()),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: "6mm Test Flat".to_string(),
            vendor: None,
            product_id: None,
            native_unit: chip_math::DisplayUnit::Millimeter,
            spindle_direction: crate::model::SpindleDirection::Cw,
            default_coolant: CoolantMode::AirBlast,
            stickout_length_mm: 20.0,
            geometry: crate::model::CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 15.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            presets,
        }
    }

    #[test]
    fn epoxy_tooling_board_and_machinable_wax_profiles_and_category_routing() {
        let epoxy = builtin_workpiece_material_by_id(EPOXY_TOOLING_BOARD_ID).unwrap();
        assert_eq!(epoxy.id, EPOXY_TOOLING_BOARD_ID);
        assert_eq!(epoxy.name, "Epoxy / Tooling Board");
        assert_eq!(epoxy.category, MaterialCategory::Composite);
        assert!((epoxy.specific_cutting_energy_w_s_mm3 - 0.20).abs() < 1e-9);
        assert!((epoxy.specific_cutting_force_n_mm2 - 200.0).abs() < 1e-9);
        assert!((epoxy.radial_force_ratio - 0.35).abs() < 1e-9);
        assert!((epoxy.min_chip_thickness_mm - 0.012).abs() < 1e-9);
        assert!((epoxy.max_recommended_chipload_factor - 0.025).abs() < 1e-9);
        assert_eq!(epoxy.recommended_sfm_range_m_min, (140.0, 420.0));
        assert!(!epoxy.gummy_chip_weld_risk);
        assert_eq!(epoxy.preferred_coolant, CoolantMode::Disabled);
        assert_eq!(
            epoxy.preset_match_keywords,
            &[
                "tooling board",
                "epoxy board",
                "epoxy",
                "renshape",
                "butterboard"
            ]
        );

        let wax = builtin_workpiece_material_by_id(MACHINABLE_WAX_ID).unwrap();
        assert_eq!(wax.id, MACHINABLE_WAX_ID);
        assert_eq!(wax.name, "Machinable Wax");
        assert_eq!(wax.category, MaterialCategory::Plastic);
        assert!((wax.specific_cutting_energy_w_s_mm3 - 0.08).abs() < 1e-9);
        assert!((wax.specific_cutting_force_n_mm2 - 80.0).abs() < 1e-9);
        assert!((wax.radial_force_ratio - 0.30).abs() < 1e-9);
        assert!((wax.min_chip_thickness_mm - 0.015).abs() < 1e-9);
        assert!((wax.max_recommended_chipload_factor - 0.035).abs() < 1e-9);
        assert_eq!(wax.recommended_sfm_range_m_min, (150.0, 450.0));
        assert!(wax.gummy_chip_weld_risk);
        assert_eq!(wax.preferred_coolant, CoolantMode::AirBlast);
        assert_eq!(
            wax.preset_match_keywords,
            &["wax", "machinable wax", "ferris"]
        );

        // "tooling board" routes to Composite, NOT Wood
        let wood = builtin_workpiece_material_by_id(HARDWOOD_PLYWOOD_ID).unwrap();
        let g10 = builtin_workpiece_material_by_id(G10_CARBON_FIBER_ID).unwrap();
        let tb_preset = make_test_preset("tb", "Tooling Board", "Tooling Board");
        assert_eq!(
            evaluate_preset_match(&tb_preset, &epoxy),
            PresetMatchQuality::Exact
        );
        assert_eq!(
            evaluate_preset_match(&tb_preset, &g10),
            PresetMatchQuality::FamilyFallback
        );
        assert_eq!(
            evaluate_preset_match(&tb_preset, &wood),
            PresetMatchQuality::Mismatch
        );

        // "wax" routes to Plastic, NOT Metal/Wood
        let delrin = builtin_workpiece_material_by_id(ACETAL_DELRIN_ID).unwrap();
        let al6061 = builtin_workpiece_material_by_id(ALUMINUM_6061_T6_ID).unwrap();
        let wax_preset = make_test_preset("wax", "Ferris Wax", "Machinable Wax");
        assert_eq!(
            evaluate_preset_match(&wax_preset, &wax),
            PresetMatchQuality::Exact
        );
        assert_eq!(
            evaluate_preset_match(&wax_preset, &delrin),
            PresetMatchQuality::FamilyFallback
        );
        assert_eq!(
            evaluate_preset_match(&wax_preset, &al6061),
            PresetMatchQuality::Mismatch
        );
    }

    #[test]
    fn preset_match_quality_distinguishes_exact_family_fallback_and_mismatch() {
        let al6061 = builtin_workpiece_material_by_id(ALUMINUM_6061_T6_ID).unwrap();
        let al6063 = builtin_workpiece_material_by_id(ALUMINUM_6063_T5_ID).unwrap();
        let al7075 = builtin_workpiece_material_by_id(ALUMINUM_7075_T6_ID).unwrap();
        let brass = builtin_workpiece_material_by_id(BRASS_C360_ID).unwrap();
        let wood = builtin_workpiece_material_by_id(HARDWOOD_PLYWOOD_ID).unwrap();

        // Explicit `material_id` beats exact-name keyword match
        let kw_exact = make_test_preset("al6061_name", "Aluminum 6061-T6", "Aluminum 6061-T6");
        let id_linked = make_test_preset("generic_p", "Shop Default", "General")
            .with_material_id(ALUMINUM_6061_T6_ID);
        let tool = make_test_tool(vec![kw_exact.clone(), id_linked.clone()]);
        let res = match_best_preset_with_quality(&tool, &al6061).unwrap();
        assert_eq!(res.preset.id, "generic_p");
        assert_eq!(res.quality, PresetMatchQuality::Exact);
        assert_eq!(res.score, 1500);
        assert_eq!(
            match_best_preset_for_material(&tool, &al6061).map(|p| p.id.as_str()),
            Some("generic_p")
        );

        // 6061 preset (both with and without `material_id`) evaluated against 7075 -> FamilyFallback
        let p6061_unlinked = make_test_preset("p6061", "Aluminum 6061", "Aluminum 6061");
        let p6061_linked = p6061_unlinked.clone().with_material_id(ALUMINUM_6061_T6_ID);
        let p6063_linked = make_test_preset("p6063", "Aluminum 6063-T5", "Aluminum 6063-T5")
            .with_material_id(ALUMINUM_6063_T5_ID);
        assert_eq!(
            evaluate_preset_match(&p6061_unlinked, &al7075),
            PresetMatchQuality::FamilyFallback
        );
        assert_eq!(
            evaluate_preset_match(&p6061_linked, &al7075),
            PresetMatchQuality::FamilyFallback
        );
        // Same-category `material_id` with non-keyword text still scores 250 (FamilyFallback)
        assert_eq!(score_preset_against_material(&id_linked, &al7075), 250);
        assert_eq!(
            evaluate_preset_match(&id_linked, &al7075),
            PresetMatchQuality::FamilyFallback
        );
        // Among 6063 and 6061 fallbacks for 7075, 6061 ranks higher while still FamilyFallback
        let al_tool = make_test_tool(vec![p6063_linked.clone(), p6061_linked.clone()]);
        let fb7075 = match_best_preset_with_quality(&al_tool, &al7075).unwrap();
        assert_eq!(fb7075.preset.id, "p6061");
        assert_eq!(fb7075.quality, PresetMatchQuality::FamilyFallback);
        assert!(fb7075.score > 0 && fb7075.score < 500);

        // 6063 against 6063 is Exact, while 6061 against 6063 is FamilyFallback
        assert_eq!(
            evaluate_preset_match(&p6063_linked, &al6063),
            PresetMatchQuality::Exact
        );
        assert_eq!(
            evaluate_preset_match(&p6061_unlinked, &al6063),
            PresetMatchQuality::FamilyFallback
        );
        assert_eq!(
            evaluate_preset_match(&p6061_linked, &al6063),
            PresetMatchQuality::FamilyFallback
        );

        // Aluminum 6061 preset against Brass C360 or Hardwood -> Mismatch (score == 0)
        assert_eq!(score_preset_against_material(&p6061_unlinked, &brass), 0);
        assert_eq!(
            evaluate_preset_match(&p6061_unlinked, &brass),
            PresetMatchQuality::Mismatch
        );
        assert_eq!(score_preset_against_material(&p6061_linked, &brass), 0);
        assert_eq!(score_preset_against_material(&p6061_unlinked, &wood), 0);
        assert_eq!(score_preset_against_material(&p6061_linked, &wood), 0);

        // Honest mismatch reporting on `match_best_preset_with_quality`
        let al_only_tool = make_test_tool(vec![p6061_linked]);
        let mismatch = match_best_preset_with_quality(&al_only_tool, &brass).unwrap();
        assert_eq!(mismatch.preset.id, "p6061");
        assert_eq!(mismatch.quality, PresetMatchQuality::Mismatch);
        assert_eq!(mismatch.score, 0);

        // Empty tool returns None
        let empty_tool = make_test_tool(Vec::new());
        assert!(match_best_preset_with_quality(&empty_tool, &al6061).is_none());
        assert!(match_best_preset_for_material(&empty_tool, &al6061).is_none());

        // Serde snake_case check
        #[cfg(feature = "fusion-import")]
        {
            assert_eq!(
                serde_json::to_string(&PresetMatchQuality::Exact).unwrap(),
                "\"exact\""
            );
            assert_eq!(
                serde_json::to_string(&PresetMatchQuality::FamilyFallback).unwrap(),
                "\"family_fallback\""
            );
            assert_eq!(
                serde_json::to_string(&PresetMatchQuality::Mismatch).unwrap(),
                "\"mismatch\""
            );
        }
    }

    #[test]
    fn infer_material_id_resolves_unambiguous_and_rejects_ambiguous_presets() {
        // Explicit valid `material_id` returns normalized canonical ID
        let explicit =
            make_test_preset("p", "Custom Label", "Unknown").with_material_id("ALUMINUM-6063-T5");
        assert_eq!(
            infer_material_id_for_preset(&explicit).as_deref(),
            Some(ALUMINUM_6063_T5_ID)
        );

        // Every built-in profile name infers back to its own canonical ID
        for mat in builtin_workpiece_materials() {
            let p = make_test_preset("preset_1", &mat.name, &mat.name);
            assert_eq!(
                infer_material_id_for_preset(&p).as_deref(),
                Some(mat.id.as_str()),
                "failed to infer canonical ID for built-in material '{}'",
                mat.name
            );
        }

        // Common real-world shorthand labels infer cleanly
        assert_eq!(
            infer_material_id_for_preset(&make_test_preset("p1", "6061 Rough", "6061 Rough"))
                .as_deref(),
            Some(ALUMINUM_6061_T6_ID)
        );
        assert_eq!(
            infer_material_id_for_preset(&make_test_preset("p2", "7075 Finish", "Aluminum 7075"))
                .as_deref(),
            Some(ALUMINUM_7075_T6_ID)
        );
        assert_eq!(
            infer_material_id_for_preset(&make_test_preset("p3", "Renshape", "Tooling Board"))
                .as_deref(),
            Some(EPOXY_TOOLING_BOARD_ID)
        );
        assert_eq!(
            infer_material_id_for_preset(&make_test_preset("p4", "Ferris Wax", "Wax")).as_deref(),
            Some(MACHINABLE_WAX_ID)
        );

        // Generic / ambiguous / multi-material / custom labels return None
        for (name, mat) in [
            ("Aluminum Roughing", "Aluminum"),
            ("Generic Wood", "Wood"),
            ("Engineering Plastic", "Plastic"),
            ("Stainless Steel 304", "Stainless Steel"),
            ("Hardwood / Acrylic", "Hardwood / Acrylic"),
            ("6061 & 7075", "Aluminum 6061 / 7075"),
            ("Titanium Ti-6Al-4V", "Titanium"),
        ] {
            let p = make_test_preset("ambig", name, mat);
            assert_eq!(
                infer_material_id_for_preset(&p),
                None,
                "expected None for ambiguous/custom preset '{name}' / '{mat}'"
            );
        }

        // Legacy TOML/JSON without `material_id` round-trips cleanly
        let legacy_preset = make_test_preset("p", "6061 Rough", "Aluminum 6061");
        let legacy_toml = toml::to_string(&legacy_preset).unwrap();
        assert!(!legacy_toml.contains("material_id"));
        let decoded: CuttingPreset = toml::from_str(&legacy_toml).unwrap();
        assert_eq!(decoded.material_id, None);
        assert_eq!(
            infer_material_id_for_preset(&decoded).as_deref(),
            Some(ALUMINUM_6061_T6_ID)
        );
        #[cfg(feature = "fusion-import")]
        {
            let legacy_json = serde_json::to_string(&legacy_preset).unwrap();
            assert!(!legacy_json.contains("material_id"));
            let decoded_json: CuttingPreset = serde_json::from_str(&legacy_json).unwrap();
            assert_eq!(decoded_json.material_id, None);
            assert_eq!(
                infer_material_id_for_preset(&decoded_json).as_deref(),
                Some(ALUMINUM_6061_T6_ID)
            );
        }

        let with_id = decoded.with_material_id(ALUMINUM_6061_T6_ID);
        let toml_text = toml::to_string(&with_id).unwrap();
        assert!(toml_text.contains("material_id = \"aluminum-6061-t6\""));
        let reloaded: CuttingPreset = toml::from_str(&toml_text).unwrap();
        assert_eq!(reloaded.material_id.as_deref(), Some(ALUMINUM_6061_T6_ID));
    }

    #[test]
    fn derive_preset_for_material_covers_all_13_materials_10_geometries_and_rpm_ceilings() {
        assert!(is_auto_material_preset_id(Some(AUTO_MATERIAL_PRESET_ID)));
        assert!(!is_auto_material_preset_id(None));
        assert!(!is_auto_material_preset_id(Some("al6061_rough")));

        let starter = crate::builtin::default_starter_tool_library();
        let mut representative_tools: Vec<Tool> = Vec::new();
        for tool in starter
            .tools
            .into_iter()
            .chain(crate::builtin::starter_undercut_tools())
        {
            let disc = std::mem::discriminant(&tool.geometry);
            if !representative_tools
                .iter()
                .any(|t| std::mem::discriminant(&t.geometry) == disc)
            {
                representative_tools.push(tool);
            }
        }
        assert_eq!(
            representative_tools.len(),
            10,
            "expected all 10 starter CutterGeometry variants in test matrix"
        );
        let mut tapered_rep = make_test_tool(Vec::new());
        tapered_rep.name = "5deg 1.0mm Tip Tapered Ball".to_string();
        tapered_rep.stickout_length_mm = 20.0;
        tapered_rep.geometry = CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: 1.0,
            taper_angle_deg: 5.0,
            flute_length_mm: 15.0,
            overall_length_mm: 38.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        };
        representative_tools.push(tapered_rep);
        assert_eq!(
            representative_tools.len(),
            11,
            "expected all 11 CutterGeometry variants in test matrix"
        );

        let mut materials = builtin_workpiece_materials();
        assert_eq!(materials.len(), 13);
        materials.push(resolve_workpiece_material(Some(
            &ProjectMaterialSelection::custom("Custom Bronze", 1.10, 1100.0, 0.009),
        )));

        for &rpm_cap in &[15_000.0_f64, 24_000.0_f64, 800.0_f64] {
            for mat in &materials {
                for tool in &representative_tools {
                    let derived = derive_preset_for_material(tool, mat, Some(rpm_cap));
                    let d = tool.geometry.cutting_diameter_mm();

                    assert_eq!(derived.id, format!("derived_{}", mat.id));
                    assert_eq!(derived.name, format!("{} (Derived)", mat.name));
                    assert_eq!(derived.material, mat.name);
                    assert_eq!(derived.material_id.as_deref(), Some(mat.id.as_str()));
                    assert_eq!(derived.coolant_override, Some(mat.preferred_coolant));
                    assert_eq!(
                        evaluate_preset_match(&derived, mat),
                        PresetMatchQuality::Exact,
                        "derived preset must match its own material as Exact ({}, {})",
                        tool.name,
                        mat.id
                    );

                    assert!(
                        derived.spindle_rpm.is_finite() && derived.spindle_rpm > 0.0,
                        "invalid rpm on {} / {}",
                        tool.name,
                        mat.id
                    );
                    assert!(
                        derived.spindle_rpm <= rpm_cap + 1e-9,
                        "rpm {} exceeded cap {} on {} / {}",
                        derived.spindle_rpm,
                        rpm_cap,
                        tool.name,
                        mat.id
                    );
                    let expected_vc = surface_speed_from_rpm(derived.spindle_rpm, d).unwrap();
                    assert!(
                        (derived.surface_speed_m_min - expected_vc).abs() < 1e-6,
                        "RPM <-> Vc mismatch on {} / {}",
                        tool.name,
                        mat.id
                    );

                    assert!(
                        derived.chipload_mm_tooth.is_finite()
                            && derived.chipload_mm_tooth >= mat.min_chip_thickness_mm * 1.35 - 1e-9,
                        "chipload {} below anti-rubbing floor on {} / {}",
                        derived.chipload_mm_tooth,
                        tool.name,
                        mat.id
                    );
                    assert!(
                        derived.cutting_feed_mm_min.is_finite()
                            && derived.cutting_feed_mm_min > 0.0
                    );
                    assert!(
                        derived.lead_feed_mm_min.is_finite()
                            && derived.lead_feed_mm_min > 0.0
                            && derived.lead_feed_mm_min <= derived.cutting_feed_mm_min + 1e-9
                    );
                    assert!(
                        derived.ramp_feed_mm_min.is_finite()
                            && derived.ramp_feed_mm_min > 0.0
                            && derived.ramp_feed_mm_min <= derived.cutting_feed_mm_min + 1e-9
                    );
                    assert!(
                        derived.plunge_feed_mm_min.is_finite()
                            && derived.plunge_feed_mm_min > 0.0
                            && derived.plunge_feed_mm_min <= derived.cutting_feed_mm_min + 1e-9
                    );
                    assert!(
                        derived.default_stepdown_mm.is_finite()
                            && derived.default_stepdown_mm > 0.0
                            && derived.default_stepover_mm.is_finite()
                            && derived.default_stepover_mm > 0.0
                    );
                }
            }
        }

        // Verify physics ordering: harder K_c reduces surface speed and stepdown; high L/D derates
        let al6061 = builtin_workpiece_material_by_id(ALUMINUM_6061_T6_ID).unwrap();
        let steel = builtin_workpiece_material_by_id(MILD_STEEL_1018_ID).unwrap();
        let wood = builtin_workpiece_material_by_id(HARDWOOD_PLYWOOD_ID).unwrap();

        let stubby = make_test_tool(Vec::new()); // 6mm, stickout 20mm (L/D = 3.33)
        let mut long_reach = stubby.clone();
        long_reach.stickout_length_mm = 48.0; // L/D = 8.0

        let p_al = derive_preset_for_material(&stubby, &al6061, Some(24_000.0));
        let p_steel = derive_preset_for_material(&stubby, &steel, Some(24_000.0));
        let p_wood = derive_preset_for_material(&stubby, &wood, Some(24_000.0));
        let p_long = derive_preset_for_material(&long_reach, &al6061, Some(24_000.0));

        assert!(p_steel.spindle_rpm < p_al.spindle_rpm);
        assert!(p_steel.default_stepdown_mm < p_al.default_stepdown_mm);
        assert!(p_al.default_stepdown_mm < p_wood.default_stepdown_mm);
        assert!(p_long.default_stepdown_mm < p_al.default_stepdown_mm);
        assert!(p_long.chipload_mm_tooth < p_al.chipload_mm_tooth);
    }

    #[test]
    fn derive_preset_for_tapered_ball_endmill_across_materials_and_tip_sizes() {
        for tip_d in [0.5_f64, 1.0_f64] {
            let mut tapered = make_test_tool(Vec::new());
            tapered.name = format!("5deg {tip_d:.1}mm Tapered Ball");
            tapered.stickout_length_mm = 20.0;
            tapered.geometry = CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: tip_d,
                taper_angle_deg: 5.0,
                flute_length_mm: 15.0,
                overall_length_mm: 38.0,
                shank_diameter_mm: 3.175,
                flutes: 2,
            };
            tapered.validate().unwrap();

            let mut straight_ball = tapered.clone();
            straight_ball.name = format!("{tip_d:.1}mm Straight Ball");
            straight_ball.geometry = CutterGeometry::BallEndmill {
                diameter_mm: tip_d,
                flute_length_mm: 15.0,
                overall_length_mm: 38.0,
                shank_diameter_mm: 3.175,
                flutes: 2,
            };

            for mat_id in [
                ALUMINUM_6061_T6_ID,
                HARDWOOD_PLYWOOD_ID,
                BRASS_C360_ID,
                ACRYLIC_PMMA_ID,
            ] {
                let mat = builtin_workpiece_material_by_id(mat_id).unwrap();
                let p_tb = derive_preset_for_material(&tapered, &mat, Some(15_000.0));
                let p_ball = derive_preset_for_material(&straight_ball, &mat, Some(15_000.0));

                assert!(p_tb.spindle_rpm.is_finite() && p_tb.spindle_rpm > 0.0);
                assert!(p_tb.spindle_rpm <= 15_000.0 + 1e-9);
                assert!(p_tb.cutting_feed_mm_min.is_finite() && p_tb.cutting_feed_mm_min > 0.0);
                assert!(
                    p_tb.default_stepdown_mm > 0.0
                        && p_tb.default_stepdown_mm <= 0.60 * tip_d + 1e-9
                );
                assert!(
                    p_tb.default_stepover_mm > 0.0
                        && p_tb.default_stepover_mm <= 0.22 * tip_d + 1e-9
                );
                // Tapered stiffness bonus allows at least as much axial engagement as an equal-tip straight micro ball
                assert!(
                    p_tb.default_stepdown_mm >= p_ball.default_stepdown_mm - 1e-9,
                    "tapered ball ap ({}) should be >= equal-tip straight ball ap ({}) on {mat_id}",
                    p_tb.default_stepdown_mm,
                    p_ball.default_stepdown_mm
                );
            }
        }
    }
}
