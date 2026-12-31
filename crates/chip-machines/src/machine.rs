use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use chip_math::Aabb3;
use chip_tools::{
    MACHINE_FILE_SUFFIX, PostProfileRef, ProfileRefError, Tool, ToolId, ToolLibrary,
    ToolValidationError,
    preset_store::{
        PresetStoreError, PresetStoreSpec, allocate_unique_custom_id, delete_user_preset_in,
        discover_presets_in, export_preset_to_path, import_preset_from_path_in, resolve_preset_in,
        save_user_preset_in, validate_slug_id,
    },
    validate_explicit_profile_file_arg,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::builtin_machines::{
    CARVERA_AIR_MACHINE_ID, CARVERA_MACHINE_ID, CARVERA_Z1_MACHINE_ID, MILO_1_5_MACHINE_ID,
    MILO_2_0_MACHINE_ID, VORON_CASCADE_MACHINE_ID, builtin_carvera_air_machine,
    builtin_carvera_machine, builtin_carvera_z1_machine, builtin_milo_1_5_machine,
    builtin_milo_2_0_machine, builtin_voron_cascade_machine,
};

pub use crate::builtin_machines::builtin_generic_machine;

/// Canonical default machine profile ID used when a project omits `machine_id`.
pub const DEFAULT_MACHINE_ID: &str = "generic";

/// Constant table of all reserved read-only built-in machine IDs.
pub const BUILTIN_MACHINE_IDS: &[&str] = &[
    DEFAULT_MACHINE_ID,
    MILO_1_5_MACHINE_ID,
    MILO_2_0_MACHINE_ID,
    VORON_CASCADE_MACHINE_ID,
    CARVERA_MACHINE_ID,
    CARVERA_AIR_MACHINE_ID,
    CARVERA_Z1_MACHINE_ID,
];

/// Shared [`PresetStoreSpec`] governing `.machine.toml` user-config storage.
pub const MACHINE_PRESET_STORE_SPEC: PresetStoreSpec = PresetStoreSpec {
    subdir_name: "machines",
    file_suffix: ".machine.toml",
    builtin_ids: BUILTIN_MACHINE_IDS,
    slug_separator: '-',
    default_slug: "custom-machine",
    custom_suffix: "-custom",
    fallback_suffix: "-imported",
    allow_uppercase_ids: false,
    preserve_dots_in_sanitize: true,
};

/// Errors raised when reading, validating, cloning, importing, exporting, or saving a `.machine.toml`.
#[derive(Debug, Error)]
pub enum MachineStorageError {
    #[error("I/O error accessing machine definition '{path}': {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse `.machine.toml`: {0}")]
    TomlParse(#[from] toml::de::Error),
    #[error("failed to serialize `.machine.toml`: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("unsupported machine definition schema version {found} (max supported: {supported})")]
    UnsupportedSchema { found: u32, supported: u32 },
    #[error("invalid machine definition '{id}': {message}")]
    Validation { id: String, message: String },
    #[error("invalid tool in machine '{machine_id}': {source}")]
    ToolValidation {
        machine_id: String,
        #[source]
        source: ToolValidationError,
    },
    #[error(
        "built-in machine definition '{id}' is read-only; clone it to create an editable custom machine"
    )]
    BuiltInReadOnly { id: String },
    #[error(
        "invalid machine id '{id}': must be non-empty and contain only lowercase ASCII letters, digits, '-', '_', or '.'"
    )]
    InvalidMachineId { id: String },
    #[error("custom machine '{id}' already exists")]
    MachineAlreadyExists { id: String },
    #[error("unknown machine definition '{id_or_path}'")]
    UnknownMachine { id_or_path: String },
    #[error("could not determine OS user configuration directory for custom machines")]
    NoUserConfigDir,
    #[error(transparent)]
    ProfileRef(#[from] ProfileRefError),
}

fn map_preset_err(err: PresetStoreError<MachineStorageError>) -> MachineStorageError {
    match err {
        PresetStoreError::InvalidId { id } => MachineStorageError::InvalidMachineId { id },
        PresetStoreError::BuiltInReadOnly { id } => MachineStorageError::BuiltInReadOnly { id },
        PresetStoreError::AlreadyExists { id } => MachineStorageError::MachineAlreadyExists { id },
        PresetStoreError::NotFound { id } => MachineStorageError::UnknownMachine { id_or_path: id },
        PresetStoreError::Io { path, source } => MachineStorageError::Io { path, source },
        PresetStoreError::Codec(e) => e,
    }
}

/// Physical XYZ axis travel envelope (`mm`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MachineTravelEnvelope {
    pub x_mm: f64,
    pub y_mm: f64,
    pub z_mm: f64,
}

impl Default for MachineTravelEnvelope {
    fn default() -> Self {
        Self {
            x_mm: 400.0,
            y_mm: 300.0,
            z_mm: 150.0,
        }
    }
}

/// Spindle speed range, power rating, and collet/shank capabilities.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineSpindleSpec {
    pub min_rpm: f64,
    pub max_rpm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_watts: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated_power_rpm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spindle_efficiency: Option<f64>,
    #[serde(default = "default_collet_type")]
    pub collet_type: String,
    #[serde(default)]
    pub supported_shank_diameters_mm: Vec<f64>,
}

fn default_collet_type() -> String {
    "ER16".to_string()
}

impl Default for MachineSpindleSpec {
    fn default() -> Self {
        Self {
            min_rpm: 1_000.0,
            max_rpm: 24_000.0,
            power_watts: Some(1_500.0),
            rated_power_rpm: None,
            spindle_efficiency: None,
            collet_type: "ER16 / ER20".to_string(),
            supported_shank_diameters_mm: vec![3.0, 3.175, 4.0, 6.0, 6.35, 8.0, 10.0, 12.0],
        }
    }
}

/// Motion limits and cycle-time kinematics for a machine definition.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MachineKinematicsSpec {
    pub max_rapid_xy_mm_min: f64,
    pub max_rapid_z_mm_min: f64,
    pub max_cut_feed_xy_mm_min: f64,
    pub max_cut_feed_z_mm_min: f64,
    pub accel_mm_s2: f64,
    pub junction_deviation_mm: f64,
    pub tool_change_time_sec: f64,
    #[serde(default = "default_max_rotary_rate_deg_min")]
    pub max_rotary_rate_deg_min: f64,
}

fn default_max_rotary_rate_deg_min() -> f64 {
    3_600.0
}

impl Default for MachineKinematicsSpec {
    fn default() -> Self {
        Self {
            max_rapid_xy_mm_min: 5_000.0,
            max_rapid_z_mm_min: 2_500.0,
            max_cut_feed_xy_mm_min: 5_000.0,
            max_cut_feed_z_mm_min: 2_500.0,
            accel_mm_s2: 500.0,
            junction_deviation_mm: 0.05,
            tool_change_time_sec: 15.0,
            max_rotary_rate_deg_min: default_max_rotary_rate_deg_min(),
        }
    }
}

/// Physical tool-changing mechanism on a CNC machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineToolChangeKind {
    #[default]
    Manual,
    QuickChange,
    AutomaticAtc,
}

impl MachineToolChangeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual Collet",
            Self::QuickChange => "Quick-Change Lever",
            Self::AutomaticAtc => "Automatic Tool Changer (ATC)",
        }
    }
}

/// Optional 4th-axis rotary module capabilities and default chuck geometry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineRotaryDefaults {
    /// Rotary axis letter (`"A"` around X, `"B"` around Y).
    #[serde(default = "default_rotary_axis")]
    pub axis: String,
    pub max_stock_diameter_mm: f64,
    pub max_stock_length_mm: f64,
    pub chuck_diameter_mm: f64,
    pub chuck_length_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_post_profile_4axis: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_post_profile_4axis_file: Option<String>,
}

impl MachineRotaryDefaults {
    /// Returns the typed 4-axis default post-processor reference, rejecting ambiguous dual
    /// `default_post_profile_4axis` + `default_post_profile_4axis_file` configurations.
    pub fn default_post_profile_4axis_ref(
        &self,
    ) -> Result<Option<PostProfileRef>, ProfileRefError> {
        PostProfileRef::from_raw_fields(
            "machine.rotary",
            self.default_post_profile_4axis.as_deref(),
            self.default_post_profile_4axis_file.as_deref(),
            true,
        )
    }

    /// Sets the 4-axis default post-processor reference, clearing the opposite field immediately.
    pub fn set_default_post_profile_4axis_ref(
        &mut self,
        post_ref: Option<PostProfileRef>,
    ) -> Result<(), ProfileRefError> {
        match post_ref {
            None => {
                self.default_post_profile_4axis = None;
                self.default_post_profile_4axis_file = None;
            }
            Some(ref r) => {
                r.validate_for_machine()?;
                match r {
                    PostProfileRef::PresetId(id) => {
                        self.default_post_profile_4axis = Some(id.clone());
                        self.default_post_profile_4axis_file = None;
                    }
                    PostProfileRef::File(path) => {
                        self.default_post_profile_4axis = None;
                        self.default_post_profile_4axis_file = Some(path.clone());
                    }
                }
            }
        }
        Ok(())
    }
}

/// Resolution policy when switching a custom machine's default post-processor while custom
/// preamble/postamble G-code lines diverge from the previous post-processor's defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostSwitchGCodePolicy {
    /// Preserve the machine's custom `program_header_override` / `program_footer_override`.
    Keep,
    /// Clear machine overrides so the machine inherits the newly linked post-processor's defaults.
    Overwrite,
}

/// Structured report describing preamble/postamble divergence when switching a machine's default
/// post-processor (kept 100% decoupled from `chip-post` by operating on `&[String]` slices).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostSwitchGCodeDivergence {
    pub header_diverges: bool,
    pub footer_diverges: bool,
    pub current_header: Vec<String>,
    pub current_footer: Vec<String>,
    pub current_post_header: Vec<String>,
    pub current_post_footer: Vec<String>,
    pub new_post_header: Vec<String>,
    pub new_post_footer: Vec<String>,
}

/// Compares `machine`'s effective preamble/postamble lines against its previous post-processor's
/// default header/footer slices.
///
/// Returns `None` when the machine is uncustomized (inherits or identically matches the current
/// post-processor's header and footer), or `Some(PostSwitchGCodeDivergence)` when custom machine
/// G-code diverges and requires an explicit [`PostSwitchGCodePolicy`] decision.
#[must_use]
pub fn check_post_switch_gcode_divergence(
    machine: &MachineDefinition,
    current_post_header: &[String],
    current_post_footer: &[String],
    new_post_header: &[String],
    new_post_footer: &[String],
) -> Option<PostSwitchGCodeDivergence> {
    let header_diverges = machine
        .program_header_override
        .as_deref()
        .is_some_and(|h| h != current_post_header);
    let footer_diverges = machine
        .program_footer_override
        .as_deref()
        .is_some_and(|f| f != current_post_footer);
    if !header_diverges && !footer_diverges {
        return None;
    }
    let current_header = machine
        .program_header_override
        .as_deref()
        .unwrap_or(current_post_header)
        .to_vec();
    let current_footer = machine
        .program_footer_override
        .as_deref()
        .unwrap_or(current_post_footer)
        .to_vec();
    Some(PostSwitchGCodeDivergence {
        header_diverges,
        footer_diverges,
        current_header,
        current_footer,
        current_post_header: current_post_header.to_vec(),
        current_post_footer: current_post_footer.to_vec(),
        new_post_header: new_post_header.to_vec(),
        new_post_footer: new_post_footer.to_vec(),
    })
}

fn validate_gcode_override_lines(
    id: &str,
    field: &str,
    lines: &[String],
) -> Result<(), MachineStorageError> {
    for (idx, line) in lines.iter().enumerate() {
        if line.chars().any(char::is_control) {
            return Err(MachineStorageError::Validation {
                id: id.to_string(),
                message: format!(
                    "{field}[{idx}] contains forbidden ASCII control characters (CR/LF/NUL)"
                ),
            });
        }
    }
    Ok(())
}

fn default_rotary_axis() -> String {
    "A".to_string()
}

fn default_post_profile() -> String {
    "grbl".to_string()
}

fn default_schema_version() -> u32 {
    MachineDefinition::CURRENT_SCHEMA_VERSION
}

/// Category of physical machine-envelope or capability violation returned by [`MachineDefinition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineLimitViolationKind {
    /// XYZ bounding span exceeds machine axis travel envelope (`travel_mm`).
    TravelExceeded,
    /// Spindle speed falls below `spindle.min_rpm` or exceeds `spindle.max_rpm`.
    SpindleRpmOutOfRange,
    /// Horizontal cutting feedrate exceeds `kinematics.max_cut_feed_xy_mm_min`.
    FeedXyExceeded,
    /// Vertical plunge feedrate exceeds `kinematics.max_cut_feed_z_mm_min`.
    FeedZExceeded,
    /// 4th-axis rotary motion requested on a 3-axis-only machine.
    RotaryUnsupported,
    /// Rotary workpiece diameter or axial length exceeds machine 4th-axis capacity.
    RotaryCapacityExceeded,
}

/// Structured machine-limit diagnostic produced by [`MachineDefinition`] limit-check methods.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineLimitViolation {
    pub kind: MachineLimitViolationKind,
    pub message: String,
}

/// Complete, self-contained `.machine.toml` CNC machine definition including its dedicated tool set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineDefinition {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip)]
    pub is_builtin: bool,
    #[serde(default)]
    pub travel_mm: MachineTravelEnvelope,
    #[serde(default)]
    pub spindle: MachineSpindleSpec,
    #[serde(default)]
    pub kinematics: MachineKinematicsSpec,
    #[serde(default)]
    pub tool_change: MachineToolChangeKind,
    #[serde(default)]
    pub has_toolsetter: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_post_profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_post_profile_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_header_override: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_footer_override: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary: Option<MachineRotaryDefaults>,
    #[serde(default)]
    pub tools: Vec<Tool>,
}

impl MachineDefinition {
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    /// Returns the typed default 3-axis post-processor reference for this machine, rejecting
    /// ambiguous dual `default_post_profile` + `default_post_profile_file` configurations.
    pub fn default_post_profile_ref(&self) -> Result<PostProfileRef, ProfileRefError> {
        let preset_opt =
            (!self.default_post_profile.is_empty()).then_some(self.default_post_profile.as_str());
        match PostProfileRef::from_raw_fields(
            "machine.default_post_profile",
            preset_opt,
            self.default_post_profile_file.as_deref(),
            true,
        )? {
            Some(r) => Ok(r),
            None => Err(ProfileRefError::InvalidPresetId {
                kind: "post",
                value: String::new(),
                reason: "default_post_profile cannot be empty".to_string(),
            }),
        }
    }

    /// Sets this machine's default 3-axis post-processor reference, clearing the opposite field.
    pub fn set_default_post_profile_ref(
        &mut self,
        post_ref: PostProfileRef,
    ) -> Result<(), ProfileRefError> {
        post_ref.validate_for_machine()?;
        match post_ref {
            PostProfileRef::PresetId(id) => {
                self.default_post_profile = id;
                self.default_post_profile_file = None;
            }
            PostProfileRef::File(path) => {
                self.default_post_profile.clear();
                self.default_post_profile_file = Some(path);
            }
        }
        Ok(())
    }

    /// Returns `true` when either custom preamble or custom postamble override lines are set.
    #[must_use]
    pub fn has_custom_program_gcode(&self) -> bool {
        self.program_header_override.is_some() || self.program_footer_override.is_some()
    }

    pub fn to_tool_library(&self) -> ToolLibrary {
        let mut lib = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: format!("{} — Tools", self.name),
            tools: self.tools.clone(),
        };
        lib.sort_deterministically();
        lib
    }

    /// Returns the deterministic set of preferred starter [`ToolId`]s defined on this machine.
    pub fn preferred_tool_ids(&self) -> BTreeSet<ToolId> {
        self.tools.iter().map(|t| t.id.clone()).collect()
    }

    pub fn tool(&self, id: &ToolId) -> Option<&Tool> {
        self.tools.iter().find(|t| &t.id == id)
    }

    pub fn sort_tools_deterministically(&mut self) {
        self.tools.sort_by(|a, b| {
            a.tool_number
                .cmp(&b.tool_number)
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    /// Validates a 3D bounding box (`mm`) against this machine's physical XYZ axis travel envelope.
    pub fn check_travel_bounds_mm(&self, bounds_mm: &Aabb3) -> Vec<MachineLimitViolation> {
        if !bounds_mm.is_valid() {
            return Vec::new();
        }
        let size = bounds_mm.size();
        let tr = &self.travel_mm;
        if size.x > tr.x_mm + 0.01 || size.y > tr.y_mm + 0.01 || size.z > tr.z_mm + 0.01 {
            vec![MachineLimitViolation {
                kind: MachineLimitViolationKind::TravelExceeded,
                message: format!(
                    "travel span ({:.1} x {:.1} x {:.1} mm) exceeds machine '{}' travel envelope ({:.1} x {:.1} x {:.1} mm).",
                    size.x, size.y, size.z, self.name, tr.x_mm, tr.y_mm, tr.z_mm,
                ),
            }]
        } else {
            Vec::new()
        }
    }

    /// Validates a finite positive spindle speed (`RPM`) against `[spindle.min_rpm, spindle.max_rpm]`.
    pub fn check_spindle_rpm(&self, rpm: f64) -> Option<MachineLimitViolation> {
        if !rpm.is_finite() || rpm <= 0.0 {
            return None;
        }
        let sp = &self.spindle;
        if rpm < sp.min_rpm - 0.5 || rpm > sp.max_rpm + 0.5 {
            Some(MachineLimitViolation {
                kind: MachineLimitViolationKind::SpindleRpmOutOfRange,
                message: format!(
                    "spindle speed {rpm:.0} RPM is outside machine '{}' spindle range ({:.0}-{:.0} RPM).",
                    self.name, sp.min_rpm, sp.max_rpm,
                ),
            })
        } else {
            None
        }
    }

    /// Validates a horizontal cutting feedrate (`mm/min`) against `kinematics.max_cut_feed_xy_mm_min`.
    pub fn check_feed_rate_mm_min(&self, feed_mm_min: f64) -> Option<MachineLimitViolation> {
        if !feed_mm_min.is_finite() || feed_mm_min <= 0.0 {
            return None;
        }
        let max_xy = self.kinematics.max_cut_feed_xy_mm_min;
        if feed_mm_min > max_xy + 0.5 {
            Some(MachineLimitViolation {
                kind: MachineLimitViolationKind::FeedXyExceeded,
                message: format!(
                    "cutting feedrate {feed_mm_min:.0} mm/min exceeds machine '{}' XY limit ({max_xy:.0} mm/min).",
                    self.name,
                ),
            })
        } else {
            None
        }
    }

    /// Validates a vertical plunge feedrate (`mm/min`) against `kinematics.max_cut_feed_z_mm_min`.
    pub fn check_plunge_feed_rate_mm_min(&self, feed_mm_min: f64) -> Option<MachineLimitViolation> {
        if !feed_mm_min.is_finite() || feed_mm_min <= 0.0 {
            return None;
        }
        let max_z = self.kinematics.max_cut_feed_z_mm_min;
        if feed_mm_min > max_z + 0.5 {
            Some(MachineLimitViolation {
                kind: MachineLimitViolationKind::FeedZExceeded,
                message: format!(
                    "plunge feedrate {feed_mm_min:.0} mm/min exceeds machine '{}' Z limit ({max_z:.0} mm/min).",
                    self.name,
                ),
            })
        } else {
            None
        }
    }

    /// Checks whether this machine supports a requested 4th-axis rotary axis letter (`'A'` or `'B'`).
    pub fn check_rotary_capability(
        &self,
        required_axis: Option<char>,
    ) -> Option<MachineLimitViolation> {
        let axis_letter = required_axis?;
        if self.rotary.is_none() {
            Some(MachineLimitViolation {
                kind: MachineLimitViolationKind::RotaryUnsupported,
                message: format!(
                    "4th-axis rotary is active ({axis_letter}-Axis), but machine '{}' is configured as 3-axis only.",
                    self.name,
                ),
            })
        } else {
            None
        }
    }

    /// Validates 4th-axis rotary capability and rotary stock diameter/length capacity (`mm`).
    pub fn check_rotary_stock_capacity_mm(
        &self,
        axis_letter: char,
        stock_diameter_mm: f64,
        stock_length_mm: f64,
    ) -> Option<MachineLimitViolation> {
        if let Some(unsupported) = self.check_rotary_capability(Some(axis_letter)) {
            return Some(unsupported);
        }
        let mrot = self.rotary.as_ref()?;
        if stock_diameter_mm > mrot.max_stock_diameter_mm + 0.01
            || stock_length_mm > mrot.max_stock_length_mm + 0.01
        {
            Some(MachineLimitViolation {
                kind: MachineLimitViolationKind::RotaryCapacityExceeded,
                message: format!(
                    "rotary stock (D={stock_diameter_mm:.1} x L={stock_length_mm:.1} mm) exceeds machine '{}' 4th-axis capacity (max D={:.1} x L={:.1} mm).",
                    self.name, mrot.max_stock_diameter_mm, mrot.max_stock_length_mm,
                ),
            })
        } else {
            None
        }
    }

    pub fn validate(&self) -> Result<(), MachineStorageError> {
        if self.schema_version > Self::CURRENT_SCHEMA_VERSION {
            return Err(MachineStorageError::UnsupportedSchema {
                found: self.schema_version,
                supported: Self::CURRENT_SCHEMA_VERSION,
            });
        }
        validate_machine_id(&self.id)?;
        if self.name.trim().is_empty() {
            return Err(MachineStorageError::Validation {
                id: self.id.clone(),
                message: "machine name cannot be empty".to_string(),
            });
        }
        let t = &self.travel_mm;
        if !(t.x_mm.is_finite()
            && t.x_mm > 0.0
            && t.y_mm.is_finite()
            && t.y_mm > 0.0
            && t.z_mm.is_finite()
            && t.z_mm > 0.0)
        {
            return Err(MachineStorageError::Validation {
                id: self.id.clone(),
                message: "travel_mm (x_mm, y_mm, z_mm) must all be finite and > 0".to_string(),
            });
        }
        let s = &self.spindle;
        if !(s.min_rpm.is_finite()
            && s.max_rpm.is_finite()
            && s.min_rpm >= 0.0
            && s.max_rpm > 0.0
            && s.min_rpm <= s.max_rpm)
        {
            return Err(MachineStorageError::Validation {
                id: self.id.clone(),
                message: format!(
                    "spindle RPM range [{}, {}] is invalid (require 0 <= min_rpm <= max_rpm and max_rpm > 0)",
                    s.min_rpm, s.max_rpm
                ),
            });
        }
        if let Some(w) = s.power_watts
            && (!w.is_finite() || w <= 0.0)
        {
            return Err(MachineStorageError::Validation {
                id: self.id.clone(),
                message: "spindle power_watts must be finite and > 0".to_string(),
            });
        }
        if let Some(rpm) = s.rated_power_rpm
            && (!rpm.is_finite() || rpm <= 0.0)
        {
            return Err(MachineStorageError::Validation {
                id: self.id.clone(),
                message: "spindle rated_power_rpm must be finite and > 0".to_string(),
            });
        }
        if let Some(eff) = s.spindle_efficiency
            && (!eff.is_finite() || !(0.05..=1.0).contains(&eff))
        {
            return Err(MachineStorageError::Validation {
                id: self.id.clone(),
                message: "spindle spindle_efficiency must be finite and in 0.05..=1.0".to_string(),
            });
        }
        let k = &self.kinematics;
        if !(k.max_rapid_xy_mm_min.is_finite()
            && k.max_rapid_xy_mm_min > 0.0
            && k.max_rapid_z_mm_min.is_finite()
            && k.max_rapid_z_mm_min > 0.0
            && k.max_cut_feed_xy_mm_min.is_finite()
            && k.max_cut_feed_xy_mm_min > 0.0
            && k.max_cut_feed_z_mm_min.is_finite()
            && k.max_cut_feed_z_mm_min > 0.0
            && k.accel_mm_s2.is_finite()
            && k.accel_mm_s2 > 0.0
            && k.junction_deviation_mm.is_finite()
            && k.junction_deviation_mm >= 0.0
            && k.tool_change_time_sec.is_finite()
            && k.tool_change_time_sec >= 0.0
            && k.max_rotary_rate_deg_min.is_finite()
            && k.max_rotary_rate_deg_min > 0.0)
        {
            return Err(MachineStorageError::Validation {
                id: self.id.clone(),
                message: "kinematics speeds/accel/rotary rates must be finite and positive"
                    .to_string(),
            });
        }
        let _ = self.default_post_profile_ref()?;
        if let Some(ref hdr) = self.program_header_override {
            validate_gcode_override_lines(&self.id, "program_header_override", hdr)?;
        }
        if let Some(ref ftr) = self.program_footer_override {
            validate_gcode_override_lines(&self.id, "program_footer_override", ftr)?;
        }
        if let Some(rot) = &self.rotary {
            let _ = rot.default_post_profile_4axis_ref()?;
            let axis = rot.axis.trim();
            if !axis.eq_ignore_ascii_case("A") && !axis.eq_ignore_ascii_case("B") {
                return Err(MachineStorageError::Validation {
                    id: self.id.clone(),
                    message: format!("rotary.axis '{}' must be 'A' or 'B'", rot.axis),
                });
            }
            if !(rot.max_stock_diameter_mm.is_finite()
                && rot.max_stock_diameter_mm > 0.0
                && rot.max_stock_length_mm.is_finite()
                && rot.max_stock_length_mm > 0.0
                && rot.chuck_diameter_mm.is_finite()
                && rot.chuck_diameter_mm > 0.0
                && rot.chuck_length_mm.is_finite()
                && rot.chuck_length_mm >= 0.0)
            {
                return Err(MachineStorageError::Validation {
                    id: self.id.clone(),
                    message: "rotary stock and chuck dimensions must be finite and > 0".to_string(),
                });
            }
        }
        for tool in &self.tools {
            tool.validate()
                .map_err(|source| MachineStorageError::ToolValidation {
                    machine_id: self.id.clone(),
                    source,
                })?;
        }
        Ok(())
    }

    pub fn to_toml_string(&self) -> Result<String, MachineStorageError> {
        let mut sorted = self.clone();
        sorted.sort_tools_deterministically();
        sorted.validate()?;
        Ok(toml::to_string_pretty(&sorted)?)
    }

    pub fn from_toml_str(text: &str) -> Result<Self, MachineStorageError> {
        let raw_val: toml::Value = toml::from_str(text)?;
        let has_default_post_id = raw_val.get("default_post_profile").is_some();
        let has_default_post_file = raw_val.get("default_post_profile_file").is_some();
        if has_default_post_id && has_default_post_file {
            return Err(MachineStorageError::ProfileRef(
                ProfileRefError::AmbiguousPostReference {
                    context: "machine.default_post_profile".to_string(),
                    preset_id: raw_val
                        .get("default_post_profile")
                        .and_then(toml::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    file_path: raw_val
                        .get("default_post_profile_file")
                        .and_then(toml::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                },
            ));
        }
        if let Some(rot_tbl) = raw_val.get("rotary").and_then(toml::Value::as_table)
            && rot_tbl.contains_key("default_post_profile_4axis")
            && rot_tbl.contains_key("default_post_profile_4axis_file")
        {
            return Err(MachineStorageError::ProfileRef(
                ProfileRefError::AmbiguousPostReference {
                    context: "machine.rotary".to_string(),
                    preset_id: rot_tbl
                        .get("default_post_profile_4axis")
                        .and_then(toml::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    file_path: rot_tbl
                        .get("default_post_profile_4axis_file")
                        .and_then(toml::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                },
            ));
        }

        let mut def: Self = toml::from_str(text)?;
        if !has_default_post_id && !has_default_post_file {
            def.default_post_profile = default_post_profile();
        }
        def.is_builtin = false;
        def.validate()?;
        def.sort_tools_deterministically();
        Ok(def)
    }

    pub fn load_from_path(path: &Path) -> Result<Self, MachineStorageError> {
        let content = std::fs::read_to_string(path).map_err(|source| MachineStorageError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::from_toml_str(&content)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), MachineStorageError> {
        export_preset_to_path(self, path, Self::to_toml_string).map_err(map_preset_err)
    }

    /// Saves a validated custom machine definition directly to an explicit `.machine.toml` path.
    pub fn save_custom_to_file(&self, path: &Path) -> Result<(), MachineStorageError> {
        let path_str = path.to_string_lossy();
        let _ = validate_explicit_profile_file_arg(&path_str, MACHINE_FILE_SUFFIX, "machine")?;
        self.save_to_path(path)
    }
}

/// Validates a machine slug ID (`[a-z0-9._-]`, non-empty, no leading `.`, no `..`).
pub fn validate_machine_id(id: &str) -> Result<(), MachineStorageError> {
    if !validate_slug_id(id, MACHINE_PRESET_STORE_SPEC.allow_uppercase_ids) {
        return Err(MachineStorageError::InvalidMachineId { id: id.to_string() });
    }
    Ok(())
}

/// Returns all compiled-in read-only [`MachineDefinition`] presets
/// (`generic`, `milo-1.5`, `milo-2.0`, `voron-cascade`, `carvera`, `carvera-air`, and `carvera-z1`).
pub fn builtin_machine_definitions() -> Vec<MachineDefinition> {
    vec![
        builtin_generic_machine(),
        builtin_milo_1_5_machine(),
        builtin_milo_2_0_machine(),
        builtin_voron_cascade_machine(),
        builtin_carvera_machine(),
        builtin_carvera_air_machine(),
        builtin_carvera_z1_machine(),
    ]
}

/// Returns `true` if `id` is a reserved read-only built-in machine ID (O(1) table lookup).
pub fn is_builtin_machine_id(id: &str) -> bool {
    MACHINE_PRESET_STORE_SPEC.is_builtin_id(id)
}

/// Returns the upgrade-safe OS user configuration directory for custom machines
/// (e.g., `~/.config/chipcutter/machines` on Linux).
pub fn user_machines_dir() -> Option<PathBuf> {
    MACHINE_PRESET_STORE_SPEC.user_dir()
}

/// Discovers all built-in (read-only) and custom user machine definitions.
pub fn load_available_machines_in(
    user_dir: Option<&Path>,
    extra_search_dir: Option<&Path>,
) -> Vec<MachineDefinition> {
    discover_presets_in(
        builtin_machine_definitions(),
        user_dir,
        extra_search_dir,
        &MACHINE_PRESET_STORE_SPEC,
        |p| MachineDefinition::load_from_path(p).ok(),
        |m| &m.id,
        |m| m.is_builtin,
        |m, _origin| m.is_builtin = false,
    )
}

/// Discovers all built-in and custom machines using the default OS user config directory.
pub fn load_available_machines(extra_search_dir: Option<&Path>) -> Vec<MachineDefinition> {
    let udir = user_machines_dir();
    load_available_machines_in(udir.as_deref(), extra_search_dir)
}

/// Resolves a machine definition strictly by ID without probing arbitrary filesystem paths.
///
/// Accepts the friendly alias `"makera-z1"` (case-insensitive) for the canonical built-in
/// `"carvera-z1"` profile unless an explicit custom user machine with ID `"makera-z1"` already
/// exists in `user_dir` or `extra_search_dir`.
pub fn resolve_machine_definition_in(
    id: &str,
    user_dir: Option<&Path>,
    extra_search_dir: Option<&Path>,
) -> Result<MachineDefinition, MachineStorageError> {
    let available = load_available_machines_in(user_dir, extra_search_dir);
    if let Some(found) = resolve_preset_in(id, available.clone(), |m| &m.id) {
        return Ok(found);
    }
    if id.trim().eq_ignore_ascii_case("makera-z1")
        && let Some(found) = resolve_preset_in(CARVERA_Z1_MACHINE_ID, available, |m| &m.id)
    {
        return Ok(found);
    }
    Err(MachineStorageError::UnknownMachine {
        id_or_path: id.to_string(),
    })
}

/// Resolves a machine definition strictly by ID using the default OS user config directory.
pub fn resolve_machine_definition(
    id: &str,
    extra_search_dir: Option<&Path>,
) -> Result<MachineDefinition, MachineStorageError> {
    let udir = user_machines_dir();
    resolve_machine_definition_in(id, udir.as_deref(), extra_search_dir)
}

/// Resolves an explicit CLI `--machine` / `machines inspect` argument, accepting either a
/// machine ID or an explicit `.machine.toml` file path provided directly by the operator.
pub fn resolve_machine_definition_cli_override_in(
    id_or_path: &str,
    user_dir: Option<&Path>,
    extra_search_dir: Option<&Path>,
) -> Result<MachineDefinition, MachineStorageError> {
    let candidate = Path::new(id_or_path);
    if candidate.is_file() {
        return MachineDefinition::load_from_path(candidate);
    }
    resolve_machine_definition_in(id_or_path, user_dir, extra_search_dir)
}

/// Resolves an explicit CLI machine override using the default OS user config directory.
pub fn resolve_machine_definition_cli_override(
    id_or_path: &str,
    extra_search_dir: Option<&Path>,
) -> Result<MachineDefinition, MachineStorageError> {
    let udir = user_machines_dir();
    resolve_machine_definition_cli_override_in(id_or_path, udir.as_deref(), extra_search_dir)
}

/// Clones any built-in or custom machine (including its complete tool set) into a new
/// mutable custom [`MachineDefinition`] with `is_builtin = false`.
pub fn clone_machine_definition(
    source: &MachineDefinition,
    new_id: impl Into<String>,
    new_name: impl Into<String>,
) -> Result<MachineDefinition, MachineStorageError> {
    let new_id = new_id.into();
    validate_machine_id(&new_id)?;
    if is_builtin_machine_id(&new_id) {
        return Err(MachineStorageError::BuiltInReadOnly { id: new_id });
    }
    let mut cloned = source.clone();
    cloned.id = new_id;
    cloned.name = new_name.into();
    cloned.is_builtin = false;
    cloned.validate()?;
    cloned.sort_tools_deterministically();
    Ok(cloned)
}

/// Saves a custom user [`MachineDefinition`] into `user_dir/<id>.machine.toml`.
pub fn save_user_machine_in(
    machine: &MachineDefinition,
    user_dir: &Path,
) -> Result<PathBuf, MachineStorageError> {
    save_user_preset_in(
        machine,
        user_dir,
        &MACHINE_PRESET_STORE_SPEC,
        |m| &m.id,
        |m| m.is_builtin,
        MachineDefinition::to_toml_string,
    )
    .map_err(map_preset_err)
}

/// Saves a custom user [`MachineDefinition`] into the OS user config directory.
pub fn save_user_machine(machine: &MachineDefinition) -> Result<PathBuf, MachineStorageError> {
    let dir = user_machines_dir().ok_or(MachineStorageError::NoUserConfigDir)?;
    save_user_machine_in(machine, &dir)
}

/// Deletes a custom user machine from `user_dir`. Rejects reserved built-in IDs.
pub fn delete_user_machine_in(id: &str, user_dir: &Path) -> Result<(), MachineStorageError> {
    delete_user_preset_in(id, user_dir, &MACHINE_PRESET_STORE_SPEC).map_err(|err| match err {
        PresetStoreError::InvalidId { id } => MachineStorageError::InvalidMachineId { id },
        PresetStoreError::BuiltInReadOnly { id } => MachineStorageError::BuiltInReadOnly { id },
        PresetStoreError::NotFound { id } => MachineStorageError::UnknownMachine { id_or_path: id },
        PresetStoreError::Io { path, source } => MachineStorageError::Io { path, source },
        PresetStoreError::AlreadyExists { id } => MachineStorageError::MachineAlreadyExists { id },
        PresetStoreError::Codec(never) => match never {},
    })
}

/// Deletes a custom user machine from the OS user config directory.
pub fn delete_user_machine(id: &str) -> Result<(), MachineStorageError> {
    let dir = user_machines_dir().ok_or(MachineStorageError::NoUserConfigDir)?;
    delete_user_machine_in(id, &dir)
}

/// Exports any machine definition (built-in or custom) as a single self-contained `.machine.toml`.
pub fn export_machine_to_path(
    machine: &MachineDefinition,
    dest: &Path,
) -> Result<(), MachineStorageError> {
    machine.save_to_path(dest)
}

/// Picks a unique non-builtin custom machine ID given `base_id` and `existing_ids`.
pub fn allocate_unique_custom_machine_id(base_id: &str, existing_ids: &[String]) -> String {
    allocate_unique_custom_id(base_id, existing_ids, &MACHINE_PRESET_STORE_SPEC)
}

/// Validates and imports a shared `.machine.toml` file into `user_dir`, ensuring `is_builtin = false`.
pub fn import_machine_from_path_in(
    src: &Path,
    user_dir: &Path,
    existing_ids: &[String],
    id_override: Option<&str>,
) -> Result<MachineDefinition, MachineStorageError> {
    import_preset_from_path_in(
        src,
        user_dir,
        existing_ids,
        id_override,
        &MACHINE_PRESET_STORE_SPEC,
        MachineDefinition::load_from_path,
        |m| &m.id,
        |m, id| m.id = id,
        |m| m.is_builtin = false,
        |m| m.is_builtin,
        MachineDefinition::to_toml_string,
    )
    .map_err(map_preset_err)
}

/// Imports a shared `.machine.toml` into the OS user config directory.
pub fn import_machine_from_path(
    src: &Path,
    id_override: Option<&str>,
) -> Result<MachineDefinition, MachineStorageError> {
    let dir = user_machines_dir().ok_or(MachineStorageError::NoUserConfigDir)?;
    let existing: Vec<String> = load_available_machines_in(Some(&dir), None)
        .into_iter()
        .map(|m| m.id)
        .collect();
    import_machine_from_path_in(src, &dir, &existing, id_override)
}
