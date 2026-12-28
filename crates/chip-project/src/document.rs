use std::{
    borrow::Borrow,
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use chip_cad::{CadDocument, MeshUnitKind, ModelTransform, load_model_bytes_cad_doc};
use chip_cam::{
    BoxAnchor27, Setup, SetupModelTransform, SetupPartPlacement, SharedAvoidRegion, StockConfig,
    StockTransform, StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::{
    builtin_sample_asset_filename, is_builtin_asset_uri, resolve_builtin_sample_asset_bytes,
};
use chip_machines::{DEFAULT_MACHINE_ID, MachineDefinition};
use chip_math::{DisplayUnit, ParamLength};
use chip_sketch::{CustomFontMap, SketchEntity, SketchFontSource, SketchLayer};
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, PresetMatchQuality, ProjectMaterialSelection, Tool, ToolId,
    WorkpieceMaterialProfile, derive_preset_for_material, evaluate_preset_match,
    is_auto_material_preset_id, match_best_preset_with_quality, resolve_workpiece_material,
};
use serde::{Deserialize, Serialize};

/// Canonical default XY sheet margin (`mm`) used by [`ProjectDocument::new_pure_2d_sheet`]
/// across both CLI (`import-2d`) and GUI (`Start New Pure-2D Sheet Job`).
pub const DEFAULT_PURE_2D_SHEET_MARGIN_MM: f64 = 3.0;

/// Semantic role of a 3D model file referenced in `ProjectDocument.models`.
///
/// [`Self::Part`] (default, omitted from TOML) represents a machined target solid that drives
/// `StockConfig::RelativeBox`, WCS anchors, and target-part gouge/excess metrology.
/// [`Self::Fixture`] represents imported workholding hardware (vises, clamps, tombstones) used
/// exclusively by `FixtureKind::ImportedModel` so it never pollutes target part bounds or stock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelRole {
    #[default]
    Part,
    Fixture,
}

impl ModelRole {
    #[inline]
    pub const fn is_part(&self) -> bool {
        matches!(self, Self::Part)
    }

    #[inline]
    pub const fn is_fixture(&self) -> bool {
        matches!(self, Self::Fixture)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Part => "Target Part",
            Self::Fixture => "Fixture / Workholding",
        }
    }
}

/// External 3D CAD (`.step`/`.stp`) or Triangle Mesh (`.stl`/`.obj`/`.3mf`) model reference
/// stored in `.chip.toml` (`09-persistence-cli.md`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    pub path: String,
    pub sha256: String,
    /// Semantic role (`part` default, omitted in TOML | `fixture` for imported workholding solids).
    #[serde(default, skip_serializing_if = "ModelRole::is_part")]
    pub role: ModelRole,
    /// Optional explicit unit override for imported triangle meshes (omitted for STEP and
    /// unit-aware 3MF files so existing `.chip.toml` diffs remain clean).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<MeshUnitKind>,
    /// Optional non-destructive model scale/rotation/translation applied in exact `f64` mm
    /// after loading (omitted when identity for full backward compatibility).
    #[serde(default, skip_serializing_if = "ModelTransform::is_identity")]
    pub transform: ModelTransform,
}

impl ModelEntry {
    pub fn new(id: impl Into<String>, path: impl Into<String>, sha256: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            path: path.into(),
            sha256: sha256.into(),
            role: ModelRole::Part,
            unit_override: None,
            transform: ModelTransform::IDENTITY,
        }
    }

    pub fn new_fixture(
        id: impl Into<String>,
        path: impl Into<String>,
        sha256: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            path: path.into(),
            sha256: sha256.into(),
            role: ModelRole::Fixture,
            unit_override: None,
            transform: ModelTransform::IDENTITY,
        }
    }
}

/// Structured breakdown of how well operations across a [`ProjectDocument`] match
/// [`ProjectDocument::effective_workpiece_material`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPresetMatchSummary {
    pub ops_with_tools: usize,
    pub exact_or_auto_count: usize,
    pub family_fallback_count: usize,
    pub mismatched_count: usize,
    pub needing_update_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PresetBucket {
    ExactOrAuto,
    FamilyFallback,
    Mismatch,
}

/// Evaluates an operation's current `preset_id` on `tool` against `material`, returning both its
/// honest summary bucket and an optional target preset ID to switch to during batch matching.
fn classify_and_recommend_preset_for_material(
    tool: &Tool,
    current_preset_id: Option<&str>,
    material: &WorkpieceMaterialProfile,
) -> (PresetBucket, Option<String>) {
    if is_auto_material_preset_id(current_preset_id) {
        return (PresetBucket::ExactOrAuto, None);
    }

    let explicit_cur = current_preset_id.and_then(|pid| tool.presets.iter().find(|p| p.id == pid));
    let effective_cur = explicit_cur.or_else(|| tool.presets.first());
    let cur_quality = effective_cur.map_or(PresetMatchQuality::Mismatch, |p| {
        evaluate_preset_match(p, material)
    });

    let bucket = match cur_quality {
        PresetMatchQuality::Exact => PresetBucket::ExactOrAuto,
        PresetMatchQuality::FamilyFallback => PresetBucket::FamilyFallback,
        PresetMatchQuality::Mismatch => PresetBucket::Mismatch,
    };

    let best = match_best_preset_with_quality(tool, material);
    let recommended = match (cur_quality, best) {
        (PresetMatchQuality::Mismatch, Some(b)) if b.quality != PresetMatchQuality::Mismatch => {
            Some(b.preset.id.clone())
        }
        (PresetMatchQuality::Mismatch, _) => Some(AUTO_MATERIAL_PRESET_ID.to_string()),
        (PresetMatchQuality::FamilyFallback, Some(b)) if b.quality == PresetMatchQuality::Exact => {
            Some(b.preset.id.clone())
        }
        (PresetMatchQuality::FamilyFallback | PresetMatchQuality::Exact, Some(b))
            if explicit_cur.is_none() =>
        {
            Some(b.preset.id.clone())
        }
        _ => None,
    };

    (bucket, recommended)
}

/// Recommends an upgraded preset ID for `tool` under `material`, returning `None` when the
/// operation's current preset is already an exact or auto match (or a valid family fallback with
/// no exact match available).
pub(crate) fn recommend_preset_for_material(
    tool: &Tool,
    current_preset_id: Option<&str>,
    material: &WorkpieceMaterialProfile,
) -> Option<String> {
    classify_and_recommend_preset_for_material(tool, current_preset_id, material).1
}

/// Selects the initial `preset_id` for a newly assigned `tool` under `material`:
/// returns the best authored preset ID when it is an [`PresetMatchQuality::Exact`] or
/// [`PresetMatchQuality::FamilyFallback`] match, and [`AUTO_MATERIAL_PRESET_ID`] when no
/// authored preset matches (`Mismatch` or empty preset list).
pub(crate) fn initial_preset_id_for_material(
    tool: &Tool,
    material: &WorkpieceMaterialProfile,
) -> String {
    match match_best_preset_with_quality(tool, material) {
        Some(best) if best.quality != PresetMatchQuality::Mismatch => best.preset.id.clone(),
        _ => AUTO_MATERIAL_PRESET_ID.to_string(),
    }
}

/// Top-level ChipCutter `.chip.toml` project document (`schema_version = 3`, backward-compatible with `1` and `2`).
///
/// Kept lightweight and free of binary/tessellation blobs so `git diff` stays clean and
/// in-memory Undo/Redo snapshots take `< 1 ms`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectDocument {
    pub schema_version: u32,
    pub project_name: String,
    #[serde(default)]
    pub display_units: DisplayUnit,
    /// Optional target CNC machine definition ID (`machines/<id>.machine.toml`);
    /// omitted when `None` (defaults cleanly to `"generic"` for full backward compatibility).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_id: Option<String>,
    /// Optional project-level workpiece stock material selection (`chip_tools::materials`);
    /// omitted when `None` (defaults cleanly to Aluminum 6061-T6 via
    /// [`Self::effective_workpiece_material`] for 100% backward compatibility).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workpiece_material: Option<ProjectMaterialSelection>,
    #[serde(default)]
    pub models: Vec<ModelEntry>,
    /// Planar 2D Sketch Layers (DXF/SVG imports, 2D CAM shapes, & Pure-2D job geometry; `11-sketches-vectors.md`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketches: Vec<SketchLayer>,
    /// Reusable named Avoid / Keep-Out regions linkable by ID across any number of operations & setups.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub avoid_regions: Vec<SharedAvoidRegion>,
    /// Project-embedded snapshots of tools referenced by operations (`04-tool-library.md`).
    #[serde(default)]
    pub tools: Vec<Tool>,
    #[serde(default)]
    pub setups: Vec<Setup>,
}

impl Default for ProjectDocument {
    fn default() -> Self {
        Self::new("Untitled Job")
    }
}

impl ProjectDocument {
    pub const CURRENT_SCHEMA_VERSION: u32 = 3;

    /// Creates a fresh project initialized with `Setup 1 — Op 1 (G54)`.
    pub fn new(project_name: impl Into<String>) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            project_name: project_name.into(),
            display_units: DisplayUnit::Millimeter,
            machine_id: None,
            workpiece_material: None,
            models: Vec::new(),
            sketches: Vec::new(),
            avoid_regions: Vec::new(),
            tools: Vec::new(),
            setups: vec![Setup::new(
                "setup_1",
                "Setup 1 — Top Op",
                WorkOffsetSlot::G54,
            )],
        }
    }

    /// Initializes a fresh Pure-2D sheet CNC project (`models = []`) with consistent
    /// `TOP_FRONT_LEFT` WCS origin, symmetric [`DEFAULT_PURE_2D_SHEET_MARGIN_MM`] XY margin,
    /// `sheet_thickness_mm` sheet Z depth, and embedded starter/global tools.
    pub fn new_pure_2d_sheet(
        name: impl Into<String>,
        sheet_thickness_mm: f64,
        display_units: DisplayUnit,
        tools: &[Tool],
    ) -> Self {
        let clamped_z = sheet_thickness_mm.max(0.5);
        let mut proj = Self::new(name);
        proj.display_units = display_units;
        proj.setups[0].name = format!("Setup 1 — {clamped_z:.1}mm Sheet (G54)");
        proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_FRONT_LEFT,
        };
        proj.setups[0].stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(DEFAULT_PURE_2D_SHEET_MARGIN_MM),
            side_neg_x: ParamLength::from_mm(DEFAULT_PURE_2D_SHEET_MARGIN_MM),
            side_pos_y: ParamLength::from_mm(DEFAULT_PURE_2D_SHEET_MARGIN_MM),
            side_neg_y: ParamLength::from_mm(DEFAULT_PURE_2D_SHEET_MARGIN_MM),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(0.0),
            bottom_offset_z: ParamLength::from_mm(0.0),
            sheet_thickness_z: ParamLength::from_mm(clamped_z),
            round_increment_mm: None,
        };
        for t in tools {
            proj.ensure_tool_embedded(t);
        }
        proj
    }

    /// Initializes a fresh 3D triangle-mesh project (`STL`/`OBJ`/`3MF`) with `TOP_CENTER` WCS,
    /// symmetric `2.0 mm` XY / `1.0 mm` top stock allowance, and embedded starter tools.
    pub fn new_from_mesh(name: impl Into<String>, model: ModelEntry, tools: &[Tool]) -> Self {
        let mut proj = Self::new(name);
        proj.models = vec![model];
        proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        proj.setups[0].stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(2.0),
            side_neg_x: ParamLength::from_mm(2.0),
            side_pos_y: ParamLength::from_mm(2.0),
            side_neg_y: ParamLength::from_mm(2.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(1.0),
            bottom_offset_z: ParamLength::from_mm(0.0),
            sheet_thickness_z: ParamLength::from_mm(12.0),
            round_increment_mm: None,
        };
        for t in tools {
            proj.ensure_tool_embedded(t);
        }
        proj
    }

    /// Updates `self.models[model_idx].transform` to `transform` and marks all Setup operations
    /// `Dirty` so regenerated toolpaths reflect the new CAD/mesh pose.
    pub(crate) fn apply_model_transform(
        &mut self,
        model_idx: usize,
        transform: ModelTransform,
    ) -> bool {
        let Some(entry) = self.models.get_mut(model_idx) else {
            return false;
        };
        entry.transform = transform;
        for setup in &mut self.setups {
            for op in &mut setup.operations {
                op.mark_dirty();
            }
        }
        true
    }

    /// Marks all operations in `self.setups[setup_idx]` and any transitive downstream
    /// `carryover_from_setup_id` Setup dependents `Dirty`, returning
    /// `(invalidated_setup_ids, invalidated_op_ids)` and leaving unrelated Setups untouched.
    pub(crate) fn mark_setup_and_carryover_dependents_dirty_returning_ids(
        &mut self,
        setup_idx: usize,
    ) -> (Vec<String>, Vec<String>) {
        let Some(target) = self.setups.get_mut(setup_idx) else {
            return (Vec::new(), Vec::new());
        };
        let mut dirty_setup_ids: Vec<String> = vec![target.id.clone()];
        let mut dirty_op_ids: Vec<String> = Vec::new();
        for op in &mut target.operations {
            op.mark_dirty();
            dirty_op_ids.push(op.id.clone());
        }
        let mut changed = true;
        while changed {
            changed = false;
            for setup in &mut self.setups {
                if let Some(ref src_id) = setup.carryover_from_setup_id
                    && dirty_setup_ids.iter().any(|id| id == src_id)
                    && !dirty_setup_ids.iter().any(|id| id == &setup.id)
                {
                    for op in &mut setup.operations {
                        op.mark_dirty();
                        dirty_op_ids.push(op.id.clone());
                    }
                    dirty_setup_ids.push(setup.id.clone());
                    changed = true;
                }
            }
        }
        (dirty_setup_ids, dirty_op_ids)
    }

    /// Marks all operations in `self.setups[setup_idx]` and any transitive downstream
    /// `carryover_from_setup_id` Setup dependents `Dirty`, leaving unrelated Setups untouched.
    pub(crate) fn mark_setup_and_carryover_dependents_dirty(&mut self, setup_idx: usize) {
        let _ = self.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);
    }

    /// Updates `self.setups[setup_idx].model_transform` to `transform` and marks only that Setup's
    /// operations (plus any transitive downstream `carryover_from_setup_id` Setup dependents)
    /// `Dirty`, leaving unrelated Setups untouched.
    #[allow(dead_code)]
    pub(crate) fn apply_setup_model_transform(
        &mut self,
        setup_idx: usize,
        transform: SetupModelTransform,
    ) -> bool {
        let Some(target) = self.setups.get_mut(setup_idx) else {
            return false;
        };
        target.model_transform = transform;
        self.mark_setup_and_carryover_dependents_dirty(setup_idx);
        true
    }

    /// Upserts `placement` into `self.setups[setup_idx].part_placements` (matching by
    /// `(model_id, body_index)`) and marks only that Setup's operations (plus any transitive
    /// downstream `carryover_from_setup_id` Setup dependents) `Dirty`, leaving unrelated Setups
    /// untouched.
    #[allow(dead_code)]
    pub(crate) fn apply_setup_part_placement(
        &mut self,
        setup_idx: usize,
        placement: SetupPartPlacement,
    ) -> bool {
        let Some(target) = self.setups.get_mut(setup_idx) else {
            return false;
        };
        if let Some(existing) = target.part_placements.iter_mut().find(|p| {
            p.matches_full_key(
                &placement.model_id,
                placement.body_index,
                placement.instance_id.as_deref(),
            )
        }) {
            *existing = placement;
        } else {
            target.part_placements.push(placement);
        }
        self.mark_setup_and_carryover_dependents_dirty(setup_idx);
        true
    }

    /// Returns the effective per-part/per-body placements for `self.setups[setup_idx]`, expanding
    /// legacy implicit mode (`part_placements.is_empty()`) without mutating the project.
    ///
    /// - When `part_placements` is non-empty, returns those explicit entries plus any newly added
    ///   `ModelRole::Part` models not yet represented (marked `included: false` so UI/CLI accurately
    ///   reflects `compose_setup_cad_document` semantics).
    /// - When `part_placements` is empty, expands every `ModelRole::Part` model (or every STEP solid
    ///   body when a model has `> 1` solid bodies) inheriting `setup.model_transform` and
    ///   `setup.target_bodies`.
    pub fn effective_setup_part_placements<D: Borrow<CadDocument>>(
        &self,
        setup_idx: usize,
        part_cads: &BTreeMap<String, D>,
    ) -> Vec<SetupPartPlacement> {
        let Some(setup) = self.setups.get(setup_idx) else {
            return Vec::new();
        };
        effective_placements_for_setup_parts(setup, &self.models, part_cads)
    }

    /// Ensures `self.setups[setup_idx].part_placements` is explicitly populated so mutating one
    /// part or STEP body preserves all sibling parts/bodies cleanly.
    ///
    /// - If `part_placements` is currently empty, seeds entries for all `ModelRole::Part` models
    ///   (expanding multi-body STEP models when `expand_model_bodies` matches or when a model has
    ///   `> 1` bodies), inheriting `setup.model_transform` and resetting `setup.model_transform`
    ///   to identity so transforms are never double-applied.
    /// - If `expand_model_bodies` is `Some(mid)` and `part_placements` currently contains a
    ///   whole-model entry (`body_index: None`) for `mid` whose loaded CAD has `> 1` bodies,
    ///   replaces that whole-model entry in place with per-body entries preserving its existing
    ///   `included` flag and `transform`.
    #[allow(dead_code)]
    pub(crate) fn seed_setup_part_placements<D: Borrow<CadDocument>>(
        &mut self,
        setup_idx: usize,
        part_cads: &BTreeMap<String, D>,
        expand_model_bodies: Option<&str>,
    ) -> bool {
        let Some(target) = self.setups.get_mut(setup_idx) else {
            return false;
        };
        seed_setup_part_placements_for_parts(target, &self.models, part_cads, expand_model_bodies);
        true
    }

    /// Updates `self.setups[setup_idx].stock_transform` to `transform` and marks only that Setup's
    /// operations (plus any transitive downstream `carryover_from_setup_id` Setup dependents)
    /// `Dirty`, leaving unrelated Setups untouched.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn apply_setup_stock_transform(
        &mut self,
        setup_idx: usize,
        transform: StockTransform,
    ) -> bool {
        let Some(target) = self.setups.get_mut(setup_idx) else {
            return false;
        };
        target.stock_transform = transform;
        self.mark_setup_and_carryover_dependents_dirty(setup_idx);
        true
    }

    /// Returns the effective target machine ID (`"generic"` when omitted).
    pub fn effective_machine_id(&self) -> &str {
        self.machine_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_MACHINE_ID)
    }

    /// Resolves the effective project-level [`WorkpieceMaterialProfile`] (defaults to
    /// Aluminum 6061-T6 when [`Self::workpiece_material`] is `None`).
    pub fn effective_workpiece_material(&self) -> WorkpieceMaterialProfile {
        resolve_workpiece_material(self.workpiece_material.as_ref())
    }

    /// Computes an honest breakdown of exact/auto matches, family fallbacks, mismatches, and
    /// operations needing preset updates across all setups for
    /// [`Self::effective_workpiece_material`].
    pub fn preset_match_summary(&self) -> ProjectPresetMatchSummary {
        let material = self.effective_workpiece_material();
        let mut summary = ProjectPresetMatchSummary::default();
        for setup in &self.setups {
            for op in &setup.operations {
                let mut op_needs = false;
                if let Some(tid) = op.tool_id.as_ref()
                    && let Some(tool) = self.tool(tid)
                {
                    summary.ops_with_tools += 1;
                    let (bucket, recommended) = classify_and_recommend_preset_for_material(
                        tool,
                        op.preset_id.as_deref(),
                        &material,
                    );
                    match bucket {
                        PresetBucket::ExactOrAuto => summary.exact_or_auto_count += 1,
                        PresetBucket::FamilyFallback => summary.family_fallback_count += 1,
                        PresetBucket::Mismatch => summary.mismatched_count += 1,
                    }
                    if recommended.is_some() {
                        op_needs = true;
                    }
                }
                if let Some(StrategyParams::VCarve(vp)) = &op.strategy
                    && vp.clearing_preset_id.is_some()
                    && let Some(ctid) = vp.clearing_tool_id.as_ref()
                    && let Some(ctool) = self.tool(ctid)
                {
                    let (_, recommended) = classify_and_recommend_preset_for_material(
                        ctool,
                        vp.clearing_preset_id.as_deref(),
                        &material,
                    );
                    if recommended.is_some() {
                        op_needs = true;
                    }
                }
                if op_needs {
                    summary.needing_update_count += 1;
                }
            }
        }
        summary
    }

    /// Counts `(ops_needing_preset_update, ops_with_assigned_tool)` across all setups for the
    /// current [`Self::effective_workpiece_material`].
    pub fn count_operations_needing_preset_match(&self) -> (usize, usize) {
        let s = self.preset_match_summary();
        (s.needing_update_count, s.ops_with_tools)
    }

    /// Updates each operation's `preset_id` (and explicit V-Carve `clearing_preset_id`, if set)
    /// to the best matching cutter preset for [`Self::effective_workpiece_material`]—upgrading
    /// mismatched tools to [`AUTO_MATERIAL_PRESET_ID`] rather than leaving an unrelated material
    /// preset—while preserving explicit user `feed_overrides` untouched and marking modified ops
    /// `Dirty`.
    ///
    /// Returns the number of operations whose preset changed.
    #[allow(dead_code)]
    pub(crate) fn apply_matching_presets_for_material(&mut self) -> usize {
        let material = self.effective_workpiece_material();
        let tools_by_id: BTreeMap<ToolId, usize> = self
            .tools
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id.clone(), i))
            .collect();

        let mut updated = 0usize;
        for setup in &mut self.setups {
            for op in &mut setup.operations {
                let mut changed = false;
                if let Some(tid) = op.tool_id.as_ref()
                    && let Some(&t_idx) = tools_by_id.get(tid)
                {
                    let (_, recommended) = classify_and_recommend_preset_for_material(
                        &self.tools[t_idx],
                        op.preset_id.as_deref(),
                        &material,
                    );
                    if let Some(target_pid) = recommended
                        && op.preset_id.as_deref() != Some(target_pid.as_str())
                    {
                        op.preset_id = Some(target_pid);
                        changed = true;
                    }
                }
                if let Some(StrategyParams::VCarve(vp)) = &mut op.strategy
                    && vp.clearing_preset_id.is_some()
                    && let Some(ctid) = vp.clearing_tool_id.as_ref()
                    && let Some(&ct_idx) = tools_by_id.get(ctid)
                {
                    let (_, recommended) = classify_and_recommend_preset_for_material(
                        &self.tools[ct_idx],
                        vp.clearing_preset_id.as_deref(),
                        &material,
                    );
                    if let Some(target_pid) = recommended
                        && vp.clearing_preset_id.as_deref() != Some(target_pid.as_str())
                    {
                        vp.clearing_preset_id = Some(target_pid);
                        changed = true;
                    }
                }
                if changed {
                    op.mark_dirty();
                    updated += 1;
                }
            }
        }
        updated
    }

    /// Synthesizes a physics-derived [`chip_tools::CuttingPreset`] for
    /// `self.setups[setup_idx].operations[op_idx]` against [`Self::effective_workpiece_material`]
    /// and `machine_max_rpm`, appends it with a unique ID onto the embedded tool's `presets`,
    /// assigns `op.preset_id` to the new concrete preset, marks the operation `Dirty`, and returns
    /// `Some(new_preset_id)`.
    pub(crate) fn materialize_derived_preset_for_op(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        machine_max_rpm: Option<f64>,
    ) -> Option<String> {
        let tool_id = self
            .setups
            .get(setup_idx)?
            .operations
            .get(op_idx)?
            .tool_id
            .clone()?;
        let tool_idx = self.tools.iter().position(|t| t.id == tool_id)?;
        let material = self.effective_workpiece_material();
        let mut derived =
            derive_preset_for_material(&self.tools[tool_idx], &material, machine_max_rpm);

        let base_id = derived.id.clone();
        if self.tools[tool_idx].presets.iter().any(|p| p.id == base_id) {
            let mut suffix = 2usize;
            derived.id = loop {
                let cand = format!("{base_id}_{suffix}");
                if !self.tools[tool_idx].presets.iter().any(|p| p.id == cand) {
                    break cand;
                }
                suffix += 1;
            };
        }

        let new_id = derived.id.clone();
        self.tools[tool_idx].presets.push(derived);
        let op = self.setups.get_mut(setup_idx)?.operations.get_mut(op_idx)?;
        op.preset_id = Some(new_id.clone());
        op.mark_dirty();
        Some(new_id)
    }

    /// Associates this project with `machine` and optionally syncs each setup's
    /// default post-processor (and 4th-axis chuck defaults when rotary is enabled)
    /// without removing already-embedded project tools.
    pub(crate) fn apply_machine_defaults(
        &mut self,
        machine: &MachineDefinition,
        sync_setups: bool,
    ) {
        self.machine_id = Some(machine.id.clone());
        if sync_setups {
            for setup in &mut self.setups {
                if !setup.rotary.is_disabled() {
                    if let Some(rot) = &machine.rotary {
                        if let Some(post4) = &rot.default_post_profile_4axis {
                            setup.post_profile = post4.clone();
                        }
                        setup.rotary.chuck_diameter = ParamLength::from_mm(rot.chuck_diameter_mm);
                        setup.rotary.chuck_length = ParamLength::from_mm(rot.chuck_length_mm);
                    }
                } else {
                    setup.post_profile = machine.default_post_profile.clone();
                }
            }
        }
    }

    pub fn sketch(&self, id: &str) -> Option<&SketchLayer> {
        self.sketches.iter().find(|s| s.id == id)
    }

    /// Looks up a project-level reusable [`SharedAvoidRegion`] by `id`.
    pub fn avoid_region(&self, id: &str) -> Option<&SharedAvoidRegion> {
        self.avoid_regions.iter().find(|r| r.id == id)
    }

    /// Looks up a mutable project-level reusable [`SharedAvoidRegion`] by `id`.
    #[allow(dead_code)]
    pub(crate) fn avoid_region_mut(&mut self, id: &str) -> Option<&mut SharedAvoidRegion> {
        self.avoid_regions.iter_mut().find(|r| r.id == id)
    }

    /// Removes the [`SharedAvoidRegion`] with `id`, prunes all stale `shared_region_ids`
    /// references across every Setup/Operation, and marks affected operations (plus downstream
    /// Rest Machining dependents) `Dirty`.
    #[allow(dead_code)]
    pub(crate) fn remove_avoid_region(&mut self, id: &str) -> bool {
        let before = self.avoid_regions.len();
        self.avoid_regions.retain(|r| r.id != id);
        let removed = self.avoid_regions.len() < before;
        for setup in &mut self.setups {
            let mut affected = Vec::new();
            for (op_idx, op) in setup.operations.iter_mut().enumerate() {
                let before_refs = op.avoid.shared_region_ids.len();
                op.avoid.shared_region_ids.retain(|rid| rid != id);
                if op.avoid.shared_region_ids.len() < before_refs {
                    affected.push(op_idx);
                }
            }
            crate::mutations::mark_ops_dirty_with_rest(setup, &affected);
        }
        removed
    }

    /// Counts how many operations across all Setups reference the [`SharedAvoidRegion`] `id`.
    pub fn avoid_region_usage_count(&self, id: &str) -> usize {
        self.setups
            .iter()
            .flat_map(|s| s.operations.iter())
            .filter(|op| op.avoid.shared_region_ids.iter().any(|rid| rid == id))
            .count()
    }

    /// Returns the primary machined target part model (`role == ModelRole::Part`), ignoring
    /// any imported workholding fixture models (`ModelRole::Fixture`).
    pub fn primary_part_model(&self) -> Option<&ModelEntry> {
        self.models.iter().find(|m| m.role.is_part())
    }

    /// Returns the index in `self.models` of the primary machined target part model.
    pub fn primary_part_model_index(&self) -> Option<usize> {
        self.models.iter().position(|m| m.role.is_part())
    }

    /// Iterates over all imported workholding fixture models (`role == ModelRole::Fixture`).
    pub fn fixture_models(&self) -> impl Iterator<Item = &ModelEntry> {
        self.models.iter().filter(|m| m.role.is_fixture())
    }

    /// Looks up any model entry (`Part` or `Fixture`) by `id`.
    pub fn model_by_id(&self, id: &str) -> Option<&ModelEntry> {
        self.models.iter().find(|m| m.id == id)
    }

    /// Loads all `ModelRole::Fixture` entries reachable from `project_dir` (or via allowlisted
    /// `builtin://sample/...` URIs) into a deterministic `model_id -> CadDocument` map ready for
    /// [`chip_cam::resolve_setup_fixtures`].
    pub fn load_fixture_cad_documents(
        &self,
        project_dir: Option<&Path>,
    ) -> BTreeMap<String, CadDocument> {
        let mut docs = BTreeMap::new();
        for entry in self.fixture_models() {
            if let Ok(doc) = load_model_entry_cad_doc_from_project(project_dir, entry) {
                docs.insert(entry.id.clone(), doc);
            }
        }
        docs
    }

    pub fn tool(&self, id: &ToolId) -> Option<&Tool> {
        self.tools.iter().find(|t| &t.id == id)
    }

    pub(crate) fn tool_mut(&mut self, id: &ToolId) -> Option<&mut Tool> {
        self.tools.iter_mut().find(|t| &t.id == id)
    }

    /// Embeds a snapshot of `global_tool` into `self.tools` if not already present.
    pub fn ensure_tool_embedded(&mut self, global_tool: &Tool) {
        if self.tool(&global_tool.id).is_none() {
            self.tools.push(global_tool.clone());
            self.sort_tools_deterministically();
        }
    }

    /// Explicitly overwrites an embedded project tool with an updated definition from the global library,
    /// marking any operations referencing that tool as `Dirty`.
    #[allow(dead_code)]
    pub(crate) fn sync_tool_from_global(&mut self, updated_tool: &Tool) {
        if let Some(existing) = self.tool_mut(&updated_tool.id) {
            *existing = updated_tool.clone();
        } else {
            self.tools.push(updated_tool.clone());
        }
        self.sort_tools_deterministically();
        for setup in &mut self.setups {
            for op in &mut setup.operations {
                if op.tool_id.as_ref() == Some(&updated_tool.id) {
                    op.mark_dirty();
                }
            }
        }
    }

    pub(crate) fn sort_tools_deterministically(&mut self) {
        self.tools.sort_by(|a, b| {
            a.tool_number
                .cmp(&b.tool_number)
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    /// Maps every referenced [`ToolId`] (both primary `op.tool_id` and V-Carve
    /// `clearing_tool_id`) to the operations that use it.
    pub fn tool_usage_map(&self) -> BTreeMap<ToolId, Vec<ToolOperationRef>> {
        let mut map: BTreeMap<ToolId, Vec<ToolOperationRef>> = BTreeMap::new();
        for (setup_idx, setup) in self.setups.iter().enumerate() {
            for (op_idx, op) in setup.operations.iter().enumerate() {
                if let Some(tid) = &op.tool_id {
                    map.entry(tid.clone()).or_default().push(ToolOperationRef {
                        setup_idx,
                        op_idx,
                        setup_name: setup.name.clone(),
                        op_name: op.name.clone(),
                        is_clearing_tool: false,
                    });
                }
                if let Some(ctid) = op.clearing_tool_id() {
                    map.entry(ctid.clone()).or_default().push(ToolOperationRef {
                        setup_idx,
                        op_idx,
                        setup_name: setup.name.clone(),
                        op_name: op.name.clone(),
                        is_clearing_tool: true,
                    });
                }
            }
        }
        map
    }

    /// Returns embedded project tools that are not referenced by any operation.
    pub fn unused_tool_ids(&self) -> Vec<ToolId> {
        let used = self.tool_usage_map();
        self.tools
            .iter()
            .filter(|t| !used.contains_key(&t.id))
            .map(|t| t.id.clone())
            .collect()
    }

    /// Removes an embedded project tool if and only if no operation references it.
    #[allow(dead_code)]
    pub(crate) fn remove_tool_if_unused(&mut self, id: &ToolId) -> bool {
        let used = self.tool_usage_map();
        if used.contains_key(id) {
            return false;
        }
        let before = self.tools.len();
        self.tools.retain(|t| &t.id != id);
        self.tools.len() < before
    }

    /// Removes all unreferenced embedded project tools and returns how many were removed.
    pub(crate) fn prune_unused_tools(&mut self) -> usize {
        let used = self.tool_usage_map();
        let before = self.tools.len();
        self.tools.retain(|t| used.contains_key(&t.id));
        before - self.tools.len()
    }

    /// Inspects all project tools referenced by operations against `target_machine.tools` and
    /// produces a deterministic replacement plan for interactive machine switching.
    pub fn plan_machine_tool_swap(
        &self,
        target_machine: &MachineDefinition,
    ) -> MachineToolSwapPlan {
        let usage_map = self.tool_usage_map();
        let mut exact_matches = Vec::new();
        let mut entries = Vec::new();

        for (tid, usages) in &usage_map {
            let Some(cur_tool) = self.tool(tid) else {
                continue;
            };
            let is_exact = target_machine
                .tools
                .iter()
                .any(|cand| chip_tools::is_exact_tool_match(cand, cur_tool));
            if is_exact {
                exact_matches.push(tid.clone());
                continue;
            }

            let cur_disc = std::mem::discriminant(&cur_tool.geometry);
            let ranked = chip_tools::rank_replacement_tools(cur_tool, &target_machine.tools);

            let suggested = ranked
                .first()
                .filter(|cand| std::mem::discriminant(&cand.geometry) == cur_disc)
                .cloned()
                .map_or(ToolSwapChoice::KeepExisting, |t| {
                    ToolSwapChoice::ReplaceWith(Box::new(t))
                });

            entries.push(ToolSwapEntry {
                current_tool: cur_tool.clone(),
                usages: usages.clone(),
                candidates: ranked,
                suggested,
            });
        }

        let unused_project_tools = self.unused_tool_ids();
        MachineToolSwapPlan {
            target_machine_id: target_machine.id.clone(),
            target_machine_name: target_machine.name.clone(),
            exact_matches,
            entries,
            unused_project_tools,
        }
    }

    /// Switches this project to `target_machine`, applies user-chosen tool replacements across all
    /// setups/operations (including V-Carve clearing tools), marks modified operations `Dirty`,
    /// and optionally prunes unreferenced tools.
    #[allow(dead_code)]
    pub(crate) fn apply_machine_tool_swap(
        &mut self,
        target_machine: &MachineDefinition,
        sync_setups: bool,
        choices: &BTreeMap<ToolId, ToolSwapChoice>,
        prune_unused: bool,
    ) -> MachineToolSwapSummary {
        self.apply_machine_defaults(target_machine, sync_setups);

        let mut replacement_map: BTreeMap<ToolId, Tool> = BTreeMap::new();
        for (old_id, choice) in choices {
            if let ToolSwapChoice::ReplaceWith(new_tool) = choice {
                self.ensure_tool_embedded(new_tool);
                replacement_map.insert(old_id.clone(), (**new_tool).clone());
            }
        }

        let material = self.effective_workpiece_material();
        let mut updated_operation_count = 0usize;
        if !replacement_map.is_empty() {
            for setup in &mut self.setups {
                for op in &mut setup.operations {
                    let mut op_changed = false;
                    if let Some(old_tid) = op.tool_id.clone()
                        && let Some(new_tool) = replacement_map.get(&old_tid)
                        && new_tool.id != old_tid
                    {
                        op.tool_id = Some(new_tool.id.clone());
                        op.preset_id = Some(initial_preset_id_for_material(new_tool, &material));
                        op.feed_overrides.clear_all();
                        op_changed = true;
                    }
                    if let Some(StrategyParams::VCarve(vp)) = &mut op.strategy
                        && let Some(old_ctid) = vp.clearing_tool_id.clone()
                        && let Some(new_tool) = replacement_map.get(&old_ctid)
                        && new_tool.id != old_ctid
                    {
                        vp.clearing_tool_id = Some(new_tool.id.clone());
                        op_changed = true;
                    }
                    if op_changed {
                        op.mark_dirty();
                        updated_operation_count += 1;
                    }
                }
            }
        }

        let pruned_unused_count = if prune_unused {
            self.prune_unused_tools()
        } else {
            0
        };
        self.sort_tools_deterministically();

        MachineToolSwapSummary {
            replaced_tool_count: replacement_map.len(),
            updated_operation_count,
            pruned_unused_count,
        }
    }

    /// Loads any custom `.ttf`/`.otf` font byte buffers referenced by [`SketchFontSource::CustomFile`]
    /// relative to `project_dir`.
    pub fn load_custom_fonts(&self, project_dir: Option<&Path>) -> CustomFontMap {
        let mut map = CustomFontMap::new();
        for sk in &self.sketches {
            for ent in &sk.entities {
                if let SketchEntity::Text(txt) = &ent.entity
                    && let SketchFontSource::CustomFile { path, sha256, .. } = &txt.font
                    && !map.contains_key(path)
                {
                    let disk_path = resolve_model_path(project_dir, path);
                    if let Ok(bytes) = std::fs::read(&disk_path) {
                        let arc_buf = Arc::new(bytes);
                        map.insert(path.clone(), Arc::clone(&arc_buf));
                        if !sha256.is_empty() {
                            map.insert(sha256.clone(), arc_buf);
                        }
                    }
                }
            }
        }
        map
    }

    /// Re-evaluates all parametric [`SketchLayer`] expressions (`stock_x`, `stock_y`, `stock_z`, etc.)
    /// against their associated [`Setup`]s and rebuilds closed [`chip_sketch::PlanarVectorRegion`]s.
    pub(crate) fn reevaluate_sketches(
        &mut self,
        cad_doc: &CadDocument,
        custom_fonts: Option<&CustomFontMap>,
    ) {
        if self.sketches.is_empty() {
            return;
        }
        let snapshot_sketches = self.sketches.clone();
        let resolved_setups: Vec<(String, chip_math::EvalContext)> = self
            .setups
            .iter()
            .filter_map(|s| {
                s.resolve_with_sketches(cad_doc, &snapshot_sketches, self.display_units)
                    .ok()
                    .map(|rs| (s.id.clone(), rs.eval_context(self.display_units)))
            })
            .collect();

        for sk in &mut self.sketches {
            let target_id = sk.anchor.setup_id();
            let ctx = resolved_setups
                .iter()
                .find(|(id, _)| id == target_id)
                .or_else(|| resolved_setups.first())
                .map(|(_, c)| c.clone())
                .unwrap_or_else(|| chip_math::EvalContext::new(self.display_units));
            sk.reevaluate(&ctx);
            sk.rebuild_regions(custom_fonts);
        }
    }
}

/// Reference from a CAM operation to an embedded project tool (`ProjectDocument::tool_usage_map`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOperationRef {
    pub setup_idx: usize,
    pub op_idx: usize,
    pub setup_name: String,
    pub op_name: String,
    pub is_clearing_tool: bool,
}

/// User selection for a project tool when switching CNC machines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToolSwapChoice {
    ReplaceWith(Box<Tool>),
    KeepExisting,
}

/// Single project tool that requires user confirmation/replacement when switching machines.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSwapEntry {
    pub current_tool: Tool,
    pub usages: Vec<ToolOperationRef>,
    /// Target machine tools sorted by geometry compatibility and closest cutting diameter.
    pub candidates: Vec<Tool>,
    pub suggested: ToolSwapChoice,
}

/// Planned tool migration summary when switching a project to a different [`MachineDefinition`].
#[derive(Debug, Clone, PartialEq)]
pub struct MachineToolSwapPlan {
    pub target_machine_id: String,
    pub target_machine_name: String,
    pub exact_matches: Vec<ToolId>,
    pub entries: Vec<ToolSwapEntry>,
    pub unused_project_tools: Vec<ToolId>,
}

impl MachineToolSwapPlan {
    /// Returns `true` when at least one operation uses a tool missing from the target machine.
    pub fn needs_user_prompt(&self) -> bool {
        !self.entries.is_empty()
    }
}

/// Summary returned after applying a [`MachineToolSwapPlan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MachineToolSwapSummary {
    pub replaced_tool_count: usize,
    pub updated_operation_count: usize,
    pub pruned_unused_count: usize,
}

/// Computes lowercase `64`-character SHA-256 hex digest of `bytes` (delegating to `chip-sketch`).
pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    chip_sketch::compute_sketch_sha256_hex(bytes)
}

/// Canonical check for whether `project.setups[setup_idx]` requires full 3D volumetric
/// (`Tri-Dexel`) stock simulation (multi-setup carryover, undercut strategies, or relieved-neck
/// undercut/thread cutters).
pub fn setup_requires_volumetric_sim(project: &ProjectDocument, setup_idx: usize) -> bool {
    project
        .setups
        .get(setup_idx)
        .is_some_and(|s| s.requires_volumetric_sim(&project.tools))
}

/// Returns `true` when `path` points inside a Linux Flatpak `xdg-document-portal` FUSE mount
/// (`/run/user/<uid>/doc/<doc-id>/...` or `/var/run/user/<uid>/doc/<doc-id>/...`).
pub fn is_flatpak_document_portal_path(path: &Path) -> bool {
    let mut comps = path.components();
    if !matches!(comps.next(), Some(Component::RootDir)) {
        return false;
    }
    let Some(Component::Normal(first)) = comps.next() else {
        return false;
    };
    let run_matched = if first == "run" {
        true
    } else if first == "var" {
        matches!(comps.next(), Some(Component::Normal(s)) if s == "run")
    } else {
        false
    };
    if !run_matched {
        return false;
    }
    if !matches!(comps.next(), Some(Component::Normal(s)) if s == "user") {
        return false;
    }
    let Some(Component::Normal(uid)) = comps.next() else {
        return false;
    };
    if uid.is_empty()
        || !uid
            .to_str()
            .is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    if !matches!(comps.next(), Some(Component::Normal(s)) if s == "doc") {
        return false;
    }
    matches!(comps.next(), Some(Component::Normal(doc_id)) if !doc_id.is_empty())
}

/// Computes a portable `/` relative path from `project_file`'s directory to `step_path` whenever
/// they share a common directory prefix; preserves `builtin://` URIs untouched and falls back to
/// `step_path` otherwise.
pub fn portable_model_path(project_file: Option<&Path>, step_path: &Path) -> String {
    if let Some(raw) = step_path.to_str()
        && is_builtin_asset_uri(raw)
    {
        return raw.to_string();
    }
    let Some(proj) = project_file else {
        return normalize_slashes(&step_path.to_string_lossy());
    };
    let Some(proj_dir) = proj.parent() else {
        return normalize_slashes(&step_path.to_string_lossy());
    };
    let proj_abs = std::fs::canonicalize(proj_dir).unwrap_or_else(|_| proj_dir.to_path_buf());
    let step_abs = std::fs::canonicalize(step_path).unwrap_or_else(|_| step_path.to_path_buf());

    if let Ok(rel) = step_abs.strip_prefix(&proj_abs) {
        return normalize_slashes(&rel.to_string_lossy());
    }

    // Never emit `../<other-doc-id>/...` across distinct Flatpak `xdg-document-portal` mounts.
    if is_flatpak_document_portal_path(&proj_abs) || is_flatpak_document_portal_path(&step_abs) {
        return normalize_slashes(&step_path.to_string_lossy());
    }

    // Also handle sibling directories (e.g., `../cad/part.step`) up to 2 parent hops
    let p_comps: Vec<Component<'_>> = proj_abs.components().collect();
    let s_comps: Vec<Component<'_>> = step_abs.components().collect();
    let common = p_comps
        .iter()
        .zip(s_comps.iter())
        .take_while(|(a, b)| a == b)
        .count();

    if common > 1 && p_comps.len().saturating_sub(common) <= 2 {
        let mut rel = PathBuf::new();
        for _ in common..p_comps.len() {
            rel.push("..");
        }
        for c in &s_comps[common..] {
            rel.push(c.as_os_str());
        }
        return normalize_slashes(&rel.to_string_lossy());
    }

    normalize_slashes(&step_path.to_string_lossy())
}

/// Resolves a stored `ModelEntry::path` relative to `project_dir` (if relative).
pub fn resolve_model_path(project_dir: Option<&Path>, stored_path: &str) -> PathBuf {
    let p = Path::new(stored_path);
    if p.is_absolute() {
        p.to_path_buf()
    } else if let Some(dir) = project_dir {
        dir.join(p)
    } else {
        p.to_path_buf()
    }
}

/// Reads raw asset bytes for either an allowlisted `builtin://sample/<slug>/<asset>` URI or a
/// filesystem path resolved relative to `project_dir`.
pub fn read_project_asset_bytes(
    project_dir: Option<&Path>,
    stored_path: &str,
) -> Result<Vec<u8>, String> {
    if is_builtin_asset_uri(stored_path) {
        return resolve_builtin_sample_asset_bytes(stored_path)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("unregistered built-in asset URI '{stored_path}'"));
    }
    let disk_path = resolve_model_path(project_dir, stored_path);
    std::fs::read(&disk_path).map_err(|e| format!("cannot read '{}': {e}", disk_path.display()))
}

/// Extracts the display/extension filename from either a `builtin://sample/...` URI or a disk path.
pub(crate) fn project_asset_source_name(stored_path: &str) -> String {
    if let Some(fname) = builtin_sample_asset_filename(stored_path) {
        return fname.to_string();
    }
    Path::new(stored_path)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("model.step")
        .to_string()
}

/// Loads a [`ModelEntry`]'s raw (untransformed) [`CadDocument`] from either `builtin://sample/...`
/// or disk relative to `project_dir`.
pub fn load_raw_model_entry_cad_doc_from_project(
    project_dir: Option<&Path>,
    entry: &ModelEntry,
) -> Result<CadDocument, String> {
    let bytes = read_project_asset_bytes(project_dir, &entry.path)?;
    let source_name = project_asset_source_name(&entry.path);
    load_model_bytes_cad_doc(&source_name, &bytes, entry.unit_override)
        .map_err(|e| format!("failed to load model '{}': {e}", entry.path))
}

/// Loads a [`ModelEntry`]'s [`CadDocument`] from either `builtin://sample/...` or disk relative to
/// `project_dir` and applies `entry.transform` in exact `f64` mm.
pub fn load_model_entry_cad_doc_from_project(
    project_dir: Option<&Path>,
    entry: &ModelEntry,
) -> Result<CadDocument, String> {
    entry
        .transform
        .validate()
        .map_err(|e| format!("invalid transform on model '{}': {e}", entry.id))?;
    let raw = load_raw_model_entry_cad_doc_from_project(project_dir, entry)?;
    if entry.transform.is_identity() {
        Ok(raw)
    } else {
        Ok(raw.transformed(&entry.transform))
    }
}

fn normalize_slashes(raw: &str) -> String {
    raw.replace('\\', "/")
}

/// Canonical free helper computing the effective per-part/per-body placements for `setup`
/// against `models` and `part_cads` without mutating the project.
///
/// Shared by [`ProjectDocument::effective_setup_part_placements`] and split-borrow GUI callers.
pub fn effective_placements_for_setup_parts<D: Borrow<CadDocument>>(
    setup: &Setup,
    models: &[ModelEntry],
    part_cads: &BTreeMap<String, D>,
) -> Vec<SetupPartPlacement> {
    if !setup.part_placements.is_empty() {
        let mut out = setup.part_placements.clone();
        for m in models.iter().filter(|m| m.role.is_part()) {
            if !out.iter().any(|p| p.model_id == m.id) {
                if let Some(doc) = part_cads.get(&m.id).map(Borrow::borrow)
                    && doc.bodies.len() > 1
                {
                    for body in &doc.bodies {
                        let mut pl = SetupPartPlacement::for_body(
                            m.id.clone(),
                            body.id.0,
                            if body.name.is_empty() {
                                None
                            } else {
                                Some(body.name.clone())
                            },
                        );
                        pl.included = false;
                        out.push(pl);
                    }
                } else {
                    let mut pl = SetupPartPlacement::new(m.id.clone());
                    pl.included = false;
                    out.push(pl);
                }
            }
        }
        return out;
    }

    let mut out = Vec::new();
    let part_models: Vec<&ModelEntry> = models.iter().filter(|m| m.role.is_part()).collect();
    let is_single_model = part_models.len() == 1;
    for m in part_models {
        if let Some(doc) = part_cads.get(&m.id).map(Borrow::borrow)
            && doc.bodies.len() > 1
        {
            for body in &doc.bodies {
                let included = if is_single_model && !setup.target_bodies.is_empty() {
                    setup.target_bodies.contains(&body.id)
                } else {
                    true
                };
                out.push(SetupPartPlacement {
                    model_id: m.id.clone(),
                    body_index: Some(body.id.0),
                    body_name_hint: if body.name.is_empty() {
                        None
                    } else {
                        Some(body.name.clone())
                    },
                    included,
                    transform: setup.model_transform,
                    ..SetupPartPlacement::default()
                });
            }
        } else {
            out.push(SetupPartPlacement {
                model_id: m.id.clone(),
                body_index: None,
                body_name_hint: None,
                included: true,
                transform: setup.model_transform,
                ..SetupPartPlacement::default()
            });
        }
    }
    out
}

/// Canonical free helper ensuring `setup.part_placements` is explicitly populated before
/// per-part mutations, delegating directly to [`effective_placements_for_setup_parts`].
///
/// Shared by [`ProjectDocument::seed_setup_part_placements`] and split-borrow GUI callers.
pub(crate) fn seed_setup_part_placements_for_parts<D: Borrow<CadDocument>>(
    setup: &mut Setup,
    models: &[ModelEntry],
    part_cads: &BTreeMap<String, D>,
    expand_model_bodies: Option<&str>,
) {
    if setup.part_placements.is_empty() {
        let seeded = effective_placements_for_setup_parts(setup, models, part_cads);
        setup.part_placements = seeded;
        setup.model_transform = SetupModelTransform::IDENTITY;
    }
    if let Some(target_mid) = expand_model_bodies
        && let Some(doc) = part_cads.get(target_mid).map(Borrow::borrow)
        && doc.bodies.len() > 1
        && let Some(pos) = setup.part_placements.iter().position(|p| {
            p.model_id == target_mid && p.body_index.is_none() && p.instance_id.is_none()
        })
    {
        let base = setup.part_placements.remove(pos);
        let mut expanded = Vec::with_capacity(doc.bodies.len());
        for body in &doc.bodies {
            expanded.push(SetupPartPlacement {
                model_id: target_mid.to_string(),
                body_index: Some(body.id.0),
                body_name_hint: if body.name.is_empty() {
                    None
                } else {
                    Some(body.name.clone())
                },
                instance_id: base.instance_id.clone(),
                pattern_id: base.pattern_id.clone(),
                included: base.included,
                transform: base.transform,
                mirror_x: base.mirror_x,
                mirror_y: base.mirror_y,
            });
        }
        for (offset, item) in expanded.into_iter().enumerate() {
            setup.part_placements.insert(pos + offset, item);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{is_flatpak_document_portal_path, portable_model_path};

    #[test]
    fn flatpak_document_portal_path_detection() {
        assert!(is_flatpak_document_portal_path(Path::new(
            "/run/user/1000/doc/a1b2c3d4/part.step"
        )));
        assert!(is_flatpak_document_portal_path(Path::new(
            "/var/run/user/1000/doc/a1b2c3d4/part.step"
        )));
        assert!(is_flatpak_document_portal_path(Path::new(
            "/run/user/0/doc/deadbeef"
        )));

        assert!(!is_flatpak_document_portal_path(Path::new(
            "/run/user/1000/doc"
        )));
        assert!(!is_flatpak_document_portal_path(Path::new(
            "/run/user/alice/doc/a1b2c3d4/part.step"
        )));
        assert!(!is_flatpak_document_portal_path(Path::new(
            "/home/user/projects/part.step"
        )));
        assert!(!is_flatpak_document_portal_path(Path::new(
            "relative/part.step"
        )));
    }

    #[test]
    fn portable_model_path_does_not_walk_across_distinct_flatpak_portal_mounts() {
        let proj = Path::new("/run/user/1000/doc/bbbb2222/job.chip.toml");
        let other_portal_step = Path::new("/run/user/1000/doc/aaaa1111/part.step");
        assert_eq!(
            portable_model_path(Some(proj), other_portal_step),
            "/run/user/1000/doc/aaaa1111/part.step"
        );

        let same_portal_step = Path::new("/run/user/1000/doc/bbbb2222/models/part.step");
        assert_eq!(
            portable_model_path(Some(proj), same_portal_step),
            "models/part.step"
        );

        let normal_proj = Path::new("/home/user/cnc/cam/job.chip.toml");
        let normal_sibling = Path::new("/home/user/cnc/cad/part.step");
        assert_eq!(
            portable_model_path(Some(normal_proj), normal_sibling),
            "../cad/part.step"
        );
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn tool_swap_handles_vcarve_clearing_tool_unused_pruning_diameter_ranking_and_keep_existing() {
        use std::collections::BTreeMap;

        use chip_cam::{Operation, OperationKind, StrategyParams};
        use chip_machines::builtin_generic_machine;
        use chip_tools::{CutterGeometry, Tool, ToolId};

        use super::{ProjectDocument, ToolSwapChoice};

        let generic = builtin_generic_machine();
        let flat6 = generic
            .tools
            .iter()
            .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
            .unwrap()
            .clone();
        let vbit60 = generic
            .tools
            .iter()
            .find(|t| OperationKind::VCarve.is_compatible_with_tool(t))
            .unwrap()
            .clone();
        let unused_ball = generic
            .tools
            .iter()
            .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
            .unwrap()
            .clone();

        let mut doc = ProjectDocument::new("Swap Test");
        doc.ensure_tool_embedded(&flat6);
        doc.ensure_tool_embedded(&vbit60);
        doc.ensure_tool_embedded(&unused_ball);

        let mut op_vcarve = Operation::new("op2", "VCarve 1", OperationKind::VCarve);
        op_vcarve.tool_id = Some(vbit60.id.clone());
        if let Some(StrategyParams::VCarve(vp)) = &mut op_vcarve.strategy {
            vp.clearing_tool_id = Some(flat6.id.clone());
        }
        doc.setups[0].operations.push(op_vcarve);

        // `remove_tool_if_unused` protects V-Carve clearing tool and prunes genuinely unused tools
        assert!(!doc.remove_tool_if_unused(&flat6.id));
        assert!(doc.remove_tool_if_unused(&unused_ball.id));
        assert!(doc.unused_tool_ids().is_empty());

        // Diameter ranking picks closer flat endmill over farther flat endmill
        let base_dia = flat6.geometry.cutting_diameter_mm();
        let mut flat_close = flat6.clone();
        flat_close.id = ToolId("target_flat_close".to_string());
        if let CutterGeometry::FlatEndmill { diameter_mm, .. } = &mut flat_close.geometry {
            *diameter_mm = base_dia + 0.35;
        }
        let mut flat_far = flat6.clone();
        flat_far.id = ToolId("target_flat_far".to_string());
        if let CutterGeometry::FlatEndmill { diameter_mm, .. } = &mut flat_far.geometry {
            *diameter_mm = (base_dia - 3.0).max(1.0);
        }

        let mut target_machine = generic.clone();
        target_machine.id = "custom_router".to_string();
        target_machine.tools = vec![flat_far, flat_close.clone(), vbit60.clone()];

        let plan = doc.plan_machine_tool_swap(&target_machine);
        assert_eq!(plan.entries.len(), 1);
        assert_eq!(
            plan.entries[0].suggested,
            ToolSwapChoice::ReplaceWith(Box::new(flat_close.clone()))
        );

        let mut choices = BTreeMap::new();
        choices.insert(
            flat6.id.clone(),
            ToolSwapChoice::ReplaceWith(Box::new(flat_close.clone())),
        );
        doc.apply_machine_tool_swap(&target_machine, true, &choices, true);
        assert_eq!(
            doc.setups[0].operations[0].clearing_tool_id(),
            Some(&flat_close.id)
        );
        assert!(doc.tool(&flat6.id).is_none());

        // Zero compatible flat endmills falls back to KeepExisting
        let mut vbit_only_machine = target_machine;
        vbit_only_machine.id = "engraver".to_string();
        vbit_only_machine.tools = vec![Tool { ..vbit60 }];
        let plan2 = doc.plan_machine_tool_swap(&vbit_only_machine);
        assert_eq!(plan2.entries.len(), 1);
        assert_eq!(plan2.entries[0].suggested, ToolSwapChoice::KeepExisting);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn workpiece_material_toml_omission_and_roundtrip() {
        use chip_tools::{
            ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, CUSTOM_WORKPIECE_MATERIAL_ID,
            ProjectMaterialSelection,
        };

        use super::ProjectDocument;

        // 1. Default project omits `workpiece_material` in TOML and resolves to 6061-T6
        let doc_default = ProjectDocument::new("Legacy Clean Job");
        assert!(doc_default.workpiece_material.is_none());
        assert_eq!(
            doc_default.effective_workpiece_material().id,
            ALUMINUM_6061_T6_ID
        );
        let toml_default = doc_default.to_toml_string().unwrap();
        assert!(!toml_default.contains("workpiece_material"));
        assert_eq!(
            ProjectDocument::from_toml_str(&toml_default)
                .unwrap()
                .workpiece_material,
            None
        );

        // 2. Built-in & custom materials roundtrip losslessly through TOML
        let mut doc_6063 = ProjectDocument::new("6063 Extrusion Bracket");
        doc_6063.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
        let toml_6063 = doc_6063.to_toml_string().unwrap();
        assert!(toml_6063.contains("material_id = \"aluminum-6063-t5\""));
        assert!(!toml_6063.contains("custom_name"));
        let reloaded_6063 = ProjectDocument::from_toml_str(&toml_6063).unwrap();
        assert_eq!(
            reloaded_6063.workpiece_material,
            doc_6063.workpiece_material
        );

        let mut doc_custom = ProjectDocument::new("Custom Billet");
        doc_custom.workpiece_material = Some(ProjectMaterialSelection::custom(
            "Shop 6063-T52",
            0.88,
            880.0,
            0.011,
        ));
        let reloaded_custom =
            ProjectDocument::from_toml_str(&doc_custom.to_toml_string().unwrap()).unwrap();
        let eff_custom = reloaded_custom.effective_workpiece_material();
        assert_eq!(eff_custom.id, CUSTOM_WORKPIECE_MATERIAL_ID);
        assert_eq!(eff_custom.name, "Shop 6063-T52");
        assert!((eff_custom.specific_cutting_energy_w_s_mm3 - 0.88).abs() < 1e-9);
        assert!((eff_custom.specific_cutting_force_n_mm2 - 880.0).abs() < 1e-9);
        assert!((eff_custom.min_chip_thickness_mm - 0.011).abs() < 1e-9);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn preset_match_summary_auto_upgrade_materialization_and_cache_invalidation() {
        use chip_cam::{Operation, OperationKind, OperationStatus};
        use chip_tools::{
            ALUMINUM_6061_T6_ID, ALUMINUM_7075_T6_ID, AUTO_MATERIAL_PRESET_ID, BRASS_C360_ID,
            MDF_ID, ProjectMaterialSelection, ToolLibrary, default_starter_tool_library,
        };

        use super::{ProjectDocument, ProjectPresetMatchSummary};
        use crate::{
            cache::compute_operation_input_hash, mutations::create_default_operation_in_setup,
        };

        let starter = default_starter_tool_library();
        let flat6 = starter.tools[0].clone(); // has 6061, plywood, delrin, steel1018 (NO brass!)
        let ball6 = starter.tools[3].clone(); // has ONLY al6061_groove

        let mut doc = ProjectDocument::new("M125 Preset Workflow");
        doc.ensure_tool_embedded(&flat6);
        doc.ensure_tool_embedded(&ball6);

        // Switch project to Aluminum 7075-T6:
        // - op1 uses `al6061_rough` -> FamilyFallback (no exact 7075 preset, so NOT needing update)
        // - op2 uses `plywood` -> Mismatch (upgradable to `al6061_rough` FamilyFallback)
        // - op3 uses `AUTO_MATERIAL_PRESET_ID` -> ExactOrAuto (NOT needing update)
        doc.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_7075_T6_ID));
        let mut op1 = Operation::new("op1", "Pocket 1", OperationKind::Pocket2D);
        op1.tool_id = Some(flat6.id.clone());
        op1.preset_id = Some("al6061_rough".to_string());
        op1.runtime_status = OperationStatus::Clean;

        let mut op2 = Operation::new("op2", "Contour 1", OperationKind::Contour2D);
        op2.tool_id = Some(flat6.id.clone());
        op2.preset_id = Some("plywood".to_string());
        op2.feed_overrides.spindle_rpm = Some(14_200.0);
        op2.runtime_status = OperationStatus::Clean;

        let mut op3 = Operation::new("op3", "Ball Finish", OperationKind::Contour2D);
        op3.tool_id = Some(ball6.id.clone());
        op3.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        op3.runtime_status = OperationStatus::Clean;

        doc.setups[0].operations = vec![op1, op2, op3];

        assert_eq!(
            doc.preset_match_summary(),
            ProjectPresetMatchSummary {
                ops_with_tools: 3,
                exact_or_auto_count: 1,
                family_fallback_count: 1,
                mismatched_count: 1,
                needing_update_count: 1,
            }
        );
        assert_eq!(doc.count_operations_needing_preset_match(), (1, 3));

        // Now switch to G10 / FR4 / Carbon Fiber where NEITHER flat6 nor ball6 has any authored preset:
        // op1 (`al6061_rough`) and op2 (`plywood`) are Mismatch, op3 (`__auto_material__`) stays ExactOrAuto!
        doc.workpiece_material = Some(ProjectMaterialSelection::builtin(
            chip_tools::G10_CARBON_FIBER_ID,
        ));
        assert_eq!(
            doc.preset_match_summary(),
            ProjectPresetMatchSummary {
                ops_with_tools: 3,
                exact_or_auto_count: 1,
                family_fallback_count: 0,
                mismatched_count: 2,
                needing_update_count: 2,
            }
        );

        let updated = doc.apply_matching_presets_for_material();
        assert_eq!(updated, 2);
        assert_eq!(
            doc.setups[0].operations[0].preset_id.as_deref(),
            Some(AUTO_MATERIAL_PRESET_ID)
        );
        assert_eq!(
            doc.setups[0].operations[1].preset_id.as_deref(),
            Some(AUTO_MATERIAL_PRESET_ID)
        );
        // Explicit feed overrides preserved, modified ops marked Dirty, untouched op3 stays Clean
        assert_eq!(
            doc.setups[0].operations[1].feed_overrides.spindle_rpm,
            Some(14_200.0)
        );
        assert_eq!(
            doc.setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            doc.setups[0].operations[1].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            doc.setups[0].operations[2].runtime_status,
            OperationStatus::Clean
        );
        // Honest summary after apply: zero mismatches, zero needing updates, idempotent!
        assert_eq!(
            doc.preset_match_summary(),
            ProjectPresetMatchSummary {
                ops_with_tools: 3,
                exact_or_auto_count: 3,
                family_fallback_count: 0,
                mismatched_count: 0,
                needing_update_count: 0,
            }
        );
        assert_eq!(doc.apply_matching_presets_for_material(), 0);

        // Creating a new op under G10 / FR4 (when tool has no composite preset) picks AUTO_MATERIAL_PRESET_ID
        let new_idx = create_default_operation_in_setup(
            &mut doc,
            &ToolLibrary::default(),
            0,
            OperationKind::Pocket2D,
        )
        .unwrap();
        assert_eq!(
            doc.setups[0].operations[new_idx].preset_id.as_deref(),
            Some(AUTO_MATERIAL_PRESET_ID)
        );

        // Cache input hash changes for AUTO_MATERIAL_PRESET_ID op when workpiece material changes,
        // while staying bit-identical for concrete-preset ops!
        let hash_auto_brass = compute_operation_input_hash(&doc, 0, 2, 1).unwrap();
        doc.workpiece_material = Some(ProjectMaterialSelection::builtin(MDF_ID));
        let hash_auto_mdf = compute_operation_input_hash(&doc, 0, 2, 1).unwrap();
        assert_ne!(hash_auto_brass, hash_auto_mdf);

        doc.setups[0].operations[0].preset_id = Some("al6061_rough".to_string());
        let hash_conc_mdf = compute_operation_input_hash(&doc, 0, 0, 1).unwrap();
        doc.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
        let hash_conc_al = compute_operation_input_hash(&doc, 0, 0, 1).unwrap();
        assert_eq!(hash_conc_mdf, hash_conc_al);

        // Materialize derived preset for op3 under Brass C360 -> appends concrete preset,
        // deduplicates on repeat, and round-trips through `.chip.toml`
        doc.workpiece_material = Some(ProjectMaterialSelection::builtin(BRASS_C360_ID));
        let mat_id_1 = doc
            .materialize_derived_preset_for_op(0, 2, Some(15_000.0))
            .unwrap();
        assert_eq!(mat_id_1, "derived_brass-c360");
        assert_eq!(
            doc.setups[0].operations[2].preset_id.as_deref(),
            Some("derived_brass-c360")
        );
        assert_eq!(
            doc.setups[0].operations[2].runtime_status,
            OperationStatus::Dirty
        );
        let ball_tool = doc.tool(&ball6.id).unwrap();
        let saved_preset = ball_tool
            .presets
            .iter()
            .find(|p| p.id == "derived_brass-c360")
            .unwrap();
        assert_eq!(saved_preset.material_id.as_deref(), Some(BRASS_C360_ID));
        assert!(saved_preset.spindle_rpm <= 15_000.0 + 1e-9);

        // Second materialization generates unique `_2` ID without overwriting the first
        let mat_id_2 = doc
            .materialize_derived_preset_for_op(0, 2, Some(24_000.0))
            .unwrap();
        assert_eq!(mat_id_2, "derived_brass-c360_2");

        // TOML round-trip preserves materialized concrete presets and `material_id`
        let toml_text = doc.to_toml_string().unwrap();
        let reloaded = ProjectDocument::from_toml_str(&toml_text).unwrap();
        let reloaded_tool = reloaded.tool(&ball6.id).unwrap();
        assert!(reloaded_tool.presets.iter().any(
            |p| p.id == "derived_brass-c360" && p.material_id.as_deref() == Some(BRASS_C360_ID)
        ));
        assert_eq!(
            reloaded.setups[0].operations[2].preset_id.as_deref(),
            Some("derived_brass-c360_2")
        );
    }

    #[test]
    fn effective_setup_part_placements_new_part_excluded_and_legacy_multibody_rules() {
        use std::{collections::BTreeMap, sync::Arc};

        use chip_cad::{BodyId, CadDocument, SolidBody};
        use chip_cam::{SetupModelTransform, SetupPartPlacement};
        use chip_math::{Aabb3, DVec3};

        use super::{ModelEntry, ProjectDocument, effective_placements_for_setup_parts};

        fn doc_with_body_ids(ids: &[u32]) -> CadDocument {
            let mut doc = CadDocument::empty();
            let aabb = Aabb3::new(DVec3::ZERO, DVec3::new(10.0, 10.0, 10.0));
            doc.aabb_mm = aabb;
            for &id in ids {
                doc.bodies.push(SolidBody {
                    id: BodyId(id),
                    name: format!("Solid_{id}"),
                    step_entity_id: None,
                    occurrence_key: None,
                    faces: Vec::new(),
                    edges: Vec::new(),
                    aabb_mm: aabb,
                });
            }
            doc
        }

        // 1. Explicit part_placements + newly added second part model:
        //    new model must be marked `included: false` with identity transform (not setup.model_transform),
        //    identically across both `CadDocument` and `Arc<CadDocument>` maps.
        let mut proj = ProjectDocument::new("explicit-new-part");
        proj.models.push(ModelEntry::new("m1", "m1.step", ""));
        proj.models.push(ModelEntry::new("m2", "m2.step", ""));
        proj.setups[0].model_transform =
            SetupModelTransform::with_euler_deg([0.0, 0.0, 45.0], [20.0, 10.0, 0.0]);
        proj.setups[0]
            .part_placements
            .push(SetupPartPlacement::new("m1"));

        let mut owned_cads = BTreeMap::new();
        owned_cads.insert("m1".to_string(), doc_with_body_ids(&[0]));
        owned_cads.insert("m2".to_string(), doc_with_body_ids(&[0]));
        let mut arc_cads = BTreeMap::new();
        for (k, v) in &owned_cads {
            arc_cads.insert(k.clone(), Arc::new(v.clone()));
        }

        let eff_owned = proj.effective_setup_part_placements(0, &owned_cads);
        let eff_arc = proj.effective_setup_part_placements(0, &arc_cads);
        let eff_free =
            effective_placements_for_setup_parts(&proj.setups[0], &proj.models, &arc_cads);
        assert_eq!(eff_owned, eff_arc);
        assert_eq!(eff_owned, eff_free);
        assert_eq!(eff_owned.len(), 2);
        assert!(eff_owned[0].included);
        assert_eq!(eff_owned[1].model_id, "m2");
        assert!(
            !eff_owned[1].included,
            "newly imported part must be excluded when setup already has explicit placements"
        );
        assert_eq!(eff_owned[1].transform, SetupModelTransform::IDENTITY);

        // 2. Legacy empty part_placements with single multi-body model & non-contiguous BodyIds:
        //    must honor target_bodies by BodyId (not loop index!).
        let mut legacy_single = ProjectDocument::new("legacy-single-mb");
        legacy_single
            .models
            .push(ModelEntry::new("mb", "mb.step", ""));
        legacy_single.setups[0].target_bodies = vec![BodyId(5)];
        let mut mb_cads = BTreeMap::new();
        mb_cads.insert("mb".to_string(), Arc::new(doc_with_body_ids(&[2, 5])));

        let eff_single = legacy_single.effective_setup_part_placements(0, &mb_cads);
        assert_eq!(eff_single.len(), 2);
        assert_eq!(eff_single[0].body_index, Some(2));
        assert!(!eff_single[0].included);
        assert_eq!(eff_single[1].body_index, Some(5));
        assert!(eff_single[1].included);

        // 3. Legacy empty part_placements with MULTIPLE models:
        //    target_bodies filter only applies when `is_single_model`, so all bodies stay included.
        let mut legacy_multi = legacy_single.clone();
        legacy_multi
            .models
            .push(ModelEntry::new("m2", "m2.step", ""));
        mb_cads.insert("m2".to_string(), Arc::new(doc_with_body_ids(&[0])));
        let eff_multi = legacy_multi.effective_setup_part_placements(0, &mb_cads);
        assert_eq!(eff_multi.len(), 3);
        assert!(
            eff_multi.iter().all(|p| p.included),
            "legacy target_bodies filter must only apply to single-model setups"
        );
    }
}
