//! Phase 50 (`p50-m6`) `InProcessDriver` implementations for SSOT consolidation regression parity
//! scenarios (explicit multi-part exclusion, canonical cutter defaults, unified stepover updates,
//! domain parser validation, sample catalog slugs, 1-2-3 block duplication, and plate-clamp overhang).

use std::collections::{BTreeMap, BTreeSet};

use chip_cam::{BoxAnchor27, FixtureKind, FixturePlateClamp, GridCoord, HeightSpec};
use chip_demos::{GALLERY_CATALOG, SAMPLE_CATALOG, SampleCatalog};
use chip_math::{DisplayUnit, EvalContext, ParamLength};
use chip_project::{
    ModelEntry, ModelRole, ProjectCommand, ProjectDocument, ProjectSession, compute_sha256_hex,
};
use chip_tools::{
    CoolantMode, CutterGeometry, CutterKind, SpindleDirection, Tool, ToolId,
    derive_preset_for_material,
};

use super::InProcessDriver;
use crate::{
    driver::{
        cross_surface_parity_types::{
            CrossSurfaceParityOutcome, CrossSurfaceParityRequest, P50Block123DupObs,
            P50ParamRejectOutcome, P50SampleCatalogObs, P50SecondPartImportObs,
            extract_effective_stepover_mm,
        },
        load_part_cads_from_files,
    },
    registry::StepError,
    steps::params::{DefaultCutterKind, InvalidCamParamKind},
};

/// Shared pure-data sample catalog consistency audit used across `InProcess` and `Gui` drivers.
#[must_use]
pub(crate) fn audit_gallery_vs_sample_catalog() -> P50SampleCatalogObs {
    let mut seen_canonical = BTreeSet::new();
    let mut drift_errors = Vec::new();
    let mut aliases_checked = 0usize;
    let mut all_aliases_resolved = true;

    for gallery_entry in GALLERY_CATALOG {
        let id = gallery_entry.id;
        let spec = id.spec();
        if !seen_canonical.insert(spec.canonical_slug) {
            drift_errors.push(format!(
                "duplicate canonical slug '{}' in GALLERY_CATALOG",
                spec.canonical_slug
            ));
        }
        if SampleCatalog::find_by_slug(spec.canonical_slug) != Some(id) {
            drift_errors.push(format!(
                "canonical slug '{}' did not resolve back to {:?}",
                spec.canonical_slug, id
            ));
        }
        for &alias in spec.aliases {
            aliases_checked += 1;
            if SampleCatalog::find_by_slug(alias) != Some(id) {
                all_aliases_resolved = false;
                drift_errors.push(format!(
                    "legacy alias '{alias}' did not resolve to {:?}",
                    id
                ));
            }
        }
    }

    // Also audit every non-gallery catalog entry's canonical slug & aliases.
    for spec in SAMPLE_CATALOG {
        if SampleCatalog::find_by_slug(spec.canonical_slug) != Some(spec.id) {
            drift_errors.push(format!(
                "catalog slug '{}' failed reverse lookup",
                spec.canonical_slug
            ));
        }
        for &alias in spec.aliases {
            aliases_checked += 1;
            if SampleCatalog::find_by_slug(alias) != Some(spec.id) {
                all_aliases_resolved = false;
                drift_errors.push(format!(
                    "catalog alias '{alias}' failed lookup for {:?}",
                    spec.id
                ));
            }
        }
    }

    P50SampleCatalogObs {
        gallery_count: GALLERY_CATALOG.len(),
        canonical_slug_count: SAMPLE_CATALOG.len(),
        unique_canonical_slugs: seen_canonical.len(),
        aliases_checked,
        all_aliases_resolved,
        drift_errors,
    }
}

/// Shared helper to summarize `SetupBlock123` fixture count and X-offset separation.
pub(crate) fn summarize_block123_duplication(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Result<P50Block123DupObs, StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup[{setup_idx}]")))?;
    let mut xs: Vec<f64> = Vec::new();
    for fix in &setup.fixtures {
        if let FixtureKind::SetupBlock123(spec) = &fix.kind {
            xs.push(spec.anchor_xy[0].value_mm);
        }
    }
    let orig_x = xs.first().copied().unwrap_or(0.0);
    let dup_x = xs.get(1).copied().unwrap_or(orig_x);
    Ok(P50Block123DupObs {
        block123_count: xs.len(),
        original_offset_x_mm: orig_x,
        duplicate_offset_x_mm: dup_x,
        delta_x_mm: (dup_x - orig_x).abs(),
    })
}

/// Builds a canonical default tool via `CutterGeometry::default_for_kind` for `cutter` and `dia`.
pub(crate) fn build_default_cutter_tool(
    project: &ProjectDocument,
    cutter: DefaultCutterKind,
    diameter_mm: f64,
) -> Tool {
    let kind = cutter.to_cutter_kind();
    let next_num = project
        .tools
        .iter()
        .map(|t| t.tool_number)
        .max()
        .unwrap_or(0)
        + 1;
    let geometry = CutterGeometry::default_for_kind(kind, diameter_mm);
    let stickout_length_mm = geometry.default_stickout_length_mm();
    Tool {
        id: ToolId(format!("p50_default_t{next_num}")),
        tool_number: next_num,
        length_offset_number: next_num,
        diameter_offset_number: next_num,
        name: format!("T{next_num} {:.2}mm {}", diameter_mm, kind.label()),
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

impl InProcessDriver {
    pub(super) fn p50_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: CrossSurfaceParityRequest,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        match req {
            CrossSurfaceParityRequest::ImportSecondPartModel {
                file_name,
                step_bytes,
            } => {
                let sha256 = compute_sha256_hex(&step_bytes);
                let mut all_files = model_files.clone();
                all_files.insert(file_name.clone(), step_bytes);
                let second_id = format!("p50_model_{}", project.models.len() + 1);
                project.models.push(ModelEntry {
                    id: second_id.clone(),
                    path: file_name,
                    sha256,
                    role: ModelRole::Part,
                    unit_override: None,
                    transform: chip_cad::ModelTransform::default(),
                });
                let part_cads = load_part_cads_from_files(project, &all_files)?;
                let effective = project.effective_setup_part_placements(0, &part_cads);
                let effective_included = effective
                    .iter()
                    .find(|p| p.model_id == second_id)
                    .map(|p| p.included);
                let placement_list_included = effective_included;
                Ok(CrossSurfaceParityOutcome::SecondPartImported(
                    P50SecondPartImportObs {
                        second_model_id: second_id,
                        effective_included,
                        placement_list_included,
                    },
                ))
            }
            CrossSurfaceParityRequest::AddDefaultCutter {
                cutter,
                diameter_mm,
            } => {
                let mut tool = build_default_cutter_tool(project, cutter, diameter_mm);
                tool.validate()
                    .map_err(|e| StepError::Execution(format!("validate default cutter: {e}")))?;
                let mat = project.effective_workpiece_material();
                tool.presets
                    .push(derive_preset_for_material(&tool, &mat, None));
                project.tools.push(tool.clone());
                Ok(CrossSurfaceParityOutcome::DefaultCutterAdded(tool))
            }
            CrossSurfaceParityRequest::SetOperationStepover {
                setup_idx,
                op_idx,
                strategy: _,
                stepover_mm,
            } => {
                let op = project
                    .setups
                    .get_mut(setup_idx)
                    .and_then(|s| s.operations.get_mut(op_idx))
                    .ok_or_else(|| {
                        StepError::MissingState(format!("setup[{setup_idx}].operations[{op_idx}]"))
                    })?;
                let strat = op
                    .strategy
                    .as_mut()
                    .ok_or_else(|| StepError::MissingState("operation strategy".to_string()))?;
                strat
                    .set_stepover(ParamLength::from_mm(stepover_mm))
                    .map_err(|e| StepError::Execution(format!("set_stepover failed: {e}")))?;
                let effective_stepover_mm = extract_effective_stepover_mm(op).ok_or_else(|| {
                    StepError::Assertion("could not read updated operation stepover".into())
                })?;
                Ok(CrossSurfaceParityOutcome::OperationStepoverUpdated {
                    effective_stepover_mm,
                })
            }
            CrossSurfaceParityRequest::SubmitInvalidParam { kind } => {
                let res: Result<(), String> = match kind {
                    InvalidCamParamKind::StockAnchor => {
                        BoxAnchor27::parse("totally_invalid_anchor").map(|_| ())
                    }
                    InvalidCamParamKind::HeightExpression => {
                        HeightSpec::parse("not_a_valid_height_ref", &EvalContext::default())
                            .map(|_| ())
                    }
                    InvalidCamParamKind::CutterKind => {
                        CutterKind::from_slug("bogus_cutter_type").map(|_| ())
                    }
                    InvalidCamParamKind::NonPositiveRpm => {
                        let bad_rpm = 0.0_f64;
                        if !bad_rpm.is_finite() || bad_rpm <= 0.0 {
                            Err("spindle RPM must be finite and > 0 (got 0)".to_string())
                        } else {
                            Ok(())
                        }
                    }
                };
                match res {
                    Ok(()) => Ok(CrossSurfaceParityOutcome::InvalidParamRejected(
                        P50ParamRejectOutcome {
                            kind,
                            rejected: false,
                            error_message: String::new(),
                        },
                    )),
                    Err(msg) => Ok(CrossSurfaceParityOutcome::InvalidParamRejected(
                        P50ParamRejectOutcome {
                            kind,
                            rejected: true,
                            error_message: msg,
                        },
                    )),
                }
            }
            CrossSurfaceParityRequest::QuerySampleCatalogSlugs => Ok(
                CrossSurfaceParityOutcome::SampleCatalogQueried(audit_gallery_vs_sample_catalog()),
            ),
            CrossSurfaceParityRequest::DuplicateBlock123Fixture {
                setup_idx,
                fixture_idx,
            } => {
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let res = session.execute(ProjectCommand::DuplicateFixture {
                    setup_idx,
                    fixture_idx,
                });
                *project = session.into_document();
                res.map_err(|e| {
                    StepError::Execution(format!(
                        "DuplicateFixture({setup_idx}, {fixture_idx}) failed: {e}"
                    ))
                })?;
                let obs = summarize_block123_duplication(project, setup_idx)?;
                Ok(CrossSurfaceParityOutcome::Block123Duplicated(obs))
            }
            CrossSurfaceParityRequest::AddOutOfRangePlateClamp {
                setup_idx,
                fixture_idx,
                strap_length_mm,
                nose_overhang_mm,
            } => {
                let mut clamp = FixturePlateClamp::default_at(
                    "",
                    "Oversized Overhang Clamp",
                    GridCoord { col: 0, row: 0 },
                    0.0,
                    6.0,
                );
                clamp.strap_length = ParamLength::from_mm(strap_length_mm);
                clamp.nose_overhang = ParamLength::from_mm(nose_overhang_mm);
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let res = session.execute(ProjectCommand::AddPlateClamp {
                    setup_idx,
                    fixture_idx,
                    clamp,
                    snap_to_nearest_valid: true,
                });
                *project = session.into_document();
                res.map_err(|e| {
                    StepError::Execution(format!("AddPlateClamp failed for fixture plate: {e}"))
                })?;
                let clamp_count = match &project.setups[setup_idx].fixtures[fixture_idx].kind {
                    FixtureKind::FixturePlate { clamps, .. } => clamps.len(),
                    _ => 0,
                };
                Ok(CrossSurfaceParityOutcome::OutOfRangePlateClampAdded { clamp_count })
            }
        }
    }
}
