//! Driver-agnostic cross-surface parity, tapered-cutter, catalog audit, and sample zero-warning
//! audit helpers shared across all 4 drivers.

use std::collections::BTreeSet;

use chip_cad::CadDocument;
use chip_cam::{FixtureKind, MachinabilityCheckKind, MachinabilitySeverity};
use chip_demos::{GALLERY_CATALOG, SAMPLE_CATALOG, SampleCatalog};
use chip_machines::{builtin_generic_machine, resolve_machine_definition};
use chip_math::DisplayUnit;
use chip_project::{
    DiagnosticSeverity, ProjectDocument, ProjectMachinabilityReport, ProjectValidationReport,
    validate_setup_machine_limits,
};
use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

use crate::{
    driver::{
        cross_surface_parity_types::{P50Block123DupObs, P50SampleCatalogObs},
        nesting_patterns_types::P47SampleAuditRecord,
    },
    registry::StepError,
    steps::params::DefaultCutterKind,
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

/// Summarizes `SetupBlock123` fixture count and X-offset separation on `setup_idx`.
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
#[must_use]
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
    crate::builders::tools::custom_tool(
        &format!("p50_default_t{next_num}"),
        next_num,
        format!("T{next_num} {:.2}mm {}", diameter_mm, kind.label()),
        stickout_length_mm,
        geometry,
    )
}

/// Builds a tapered ball-nose cutter candidate for positive/negative validation parity scenarios.
#[must_use]
pub(crate) fn build_tapered_ball_candidate(
    project: &ProjectDocument,
    tip_diameter_mm: f64,
    taper_angle_deg: f64,
    flute_length_mm: f64,
    shank_diameter_mm: f64,
    overall_length_mm: f64,
) -> Tool {
    let next_num = project
        .tools
        .iter()
        .map(|t| t.tool_number)
        .max()
        .unwrap_or(0)
        + 1;
    let stickout_length_mm = (flute_length_mm + 4.0).min(overall_length_mm.max(flute_length_mm));
    Tool {
        id: ToolId(format!("p49_tapered_ball_t{next_num}")),
        tool_number: next_num,
        length_offset_number: next_num,
        diameter_offset_number: next_num,
        name: format!("T{next_num} Tapered Ball R{:.2}mm", 0.5 * tip_diameter_mm),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm,
        geometry: CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes: 2,
        },
        presets: Vec::new(),
    }
}

/// Builds a [`P47SampleAuditRecord`] from a project, validation report, and machinability report.
#[must_use]
pub(crate) fn assemble_sample_audit_record(
    slug: &str,
    project: &ProjectDocument,
    val_report: &ProjectValidationReport,
    mach_report: &ProjectMachinabilityReport,
    cad_opt: Option<&CadDocument>,
) -> P47SampleAuditRecord {
    let mat = project.effective_workpiece_material();
    let machine = resolve_machine_definition(project.effective_machine_id(), None)
        .unwrap_or_else(|_| builtin_generic_machine());

    let mut validation_errors = Vec::new();
    let mut validation_warnings = Vec::new();
    for d in &val_report.diagnostics {
        let msg = format!("[{}] {}", d.scope, d.message);
        match d.severity {
            DiagnosticSeverity::Error => validation_errors.push(msg),
            DiagnosticSeverity::Warning => validation_warnings.push(msg),
        }
    }

    let preset_summary = project.preset_match_summary();

    let mut machine_limit_warnings = Vec::new();
    for (s_idx, setup) in project.setups.iter().enumerate() {
        for w in validate_setup_machine_limits(project, setup, &machine, cad_opt) {
            machine_limit_warnings.push(format!("setup {s_idx} '{}': {w}", setup.name));
        }
    }

    let mut material_mismatch_findings = Vec::new();
    let mut machinability_warnings = Vec::new();
    let mut machinability_criticals = Vec::new();
    for setup_rep in &mach_report.setups {
        for op_rep in &setup_rep.operations {
            if op_rep.suppressed {
                continue;
            }
            for f in &op_rep.findings {
                let text = format!(
                    "[setup='{}' op='{}' {:?}] {}: {}",
                    setup_rep.setup_name, op_rep.op_name, f.kind, f.title, f.detail
                );
                if f.kind == MachinabilityCheckKind::PresetMaterialMismatch {
                    material_mismatch_findings.push(text.clone());
                }
                match f.severity {
                    MachinabilitySeverity::Warning => machinability_warnings.push(text),
                    MachinabilitySeverity::Critical => machinability_criticals.push(text),
                    MachinabilitySeverity::Info | MachinabilitySeverity::Ok => {}
                }
            }
        }
    }

    P47SampleAuditRecord {
        slug: slug.to_string(),
        workpiece_material_id: mat.id.clone(),
        workpiece_material_name: mat.name.clone(),
        validation_errors,
        validation_warnings,
        preset_mismatched_count: preset_summary.mismatched_count,
        preset_needing_update_count: preset_summary.needing_update_count,
        machine_limit_warnings,
        material_mismatch_findings,
        machinability_warnings,
        machinability_criticals,
    }
}
