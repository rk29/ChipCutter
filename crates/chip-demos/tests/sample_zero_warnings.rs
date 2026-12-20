#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Permanent 50-sample zero-warning regression gate across every built-in sample & tutorial in
//! [`chip_demos::SAMPLE_CATALOG`].
//!
//! Verifies that opening any built-in sample project with the starter tool library produces:
//! - `0` [`chip_project::validate_project`] errors or warnings,
//! - `0` `preset_match_summary()` mismatched presets or operations needing preset updates,
//! - `0` [`chip_project::validate_setup_machine_limits`] warnings across every setup, and
//! - `0` [`chip_cam::MachinabilitySeverity::Warning`] or [`chip_cam::MachinabilitySeverity::Critical`]
//!   findings from [`chip_project::analyze_project_machinability`] (including `PresetMaterialMismatch`).

use chip_cad::{CadDocument, TopologyGraph, load_model_bytes_cad_doc};
use chip_cam::{MachinabilityCheckKind, MachinabilitySeverity};
use chip_demos::{SAMPLE_CATALOG, SampleAssetKind, SampleBuildContext};
use chip_machines::{builtin_generic_machine, resolve_machine_definition};
use chip_project::{
    DiagnosticSeverity, analyze_project_machinability, compose_setup_cad_document,
    compute_sha256_hex, load_project_part_cads, validate_project, validate_project_with_parts,
    validate_setup_machine_limits,
};
use chip_tools::default_starter_tool_library;

#[test]
fn all_50_builtin_samples_pass_zero_warning_audit() {
    assert!(
        SAMPLE_CATALOG.len() >= 55,
        "expected at least 55 built-in samples in SAMPLE_CATALOG, got {}",
        SAMPLE_CATALOG.len()
    );

    let starter_tools = default_starter_tool_library().tools;
    let mut violations: Vec<String> = Vec::new();
    let mut total_validation_errors = 0usize;
    let mut total_validation_warnings = 0usize;
    let mut total_preset_mismatches = 0usize;
    let mut total_preset_needing_update = 0usize;
    let mut total_machine_limit_warnings = 0usize;
    let mut total_machinability_warnings = 0usize;
    let mut total_machinability_criticals = 0usize;
    let mut total_preset_material_mismatch_findings = 0usize;

    for spec in SAMPLE_CATALOG {
        let slug = spec.canonical_slug;
        let asset_bytes = spec
            .id
            .generate_asset_bytes()
            .unwrap_or_else(|e| panic!("sample '{slug}' generate_asset_bytes failed: {e}"));
        let sha256_hex = asset_bytes
            .as_deref()
            .map(compute_sha256_hex)
            .unwrap_or_default();

        let loaded_cad: Option<CadDocument> = match (spec.asset_kind, asset_bytes.as_deref()) {
            (
                SampleAssetKind::Step
                | SampleAssetKind::Stl
                | SampleAssetKind::Obj
                | SampleAssetKind::ThreeMf,
                Some(bytes),
            ) => Some(
                load_model_bytes_cad_doc(spec.default_filename, bytes, None)
                    .unwrap_or_else(|e| panic!("sample '{slug}' CAD load failed: {e}")),
            ),
            _ => None,
        };
        let topo = loaded_cad.as_ref().map(TopologyGraph::build);

        let project = spec
            .id
            .build_project(&SampleBuildContext {
                doc: loaded_cad.as_ref(),
                topo: topo.as_ref(),
                asset_path: None,
                sha256_hex: &sha256_hex,
                available_tools: &starter_tools,
                empty_project: false,
            })
            .unwrap_or_else(|e| panic!("sample '{slug}' build_project failed: {e}"));

        let machine = resolve_machine_definition(project.effective_machine_id(), None)
            .unwrap_or_else(|_| builtin_generic_machine());

        let has_multi_part_or_placements =
            project.models.iter().filter(|m| m.role.is_part()).count() > 1
                || project.setups.iter().any(|s| !s.part_placements.is_empty());
        let part_cads =
            if has_multi_part_or_placements {
                Some(load_project_part_cads(&project, None).unwrap_or_else(|e| {
                    panic!("sample '{slug}' load_project_part_cads failed: {e}")
                }))
            } else {
                None
            };
        let composed_setup0_cad = part_cads.as_ref().map(|parts| {
            compose_setup_cad_document(&project, 0, parts)
                .unwrap_or_else(|e| panic!("sample '{slug}' compose setup 0 failed: {e}"))
                .doc
        });

        // 1. Project validation (0 errors, 0 warnings)
        let val_report = if let Some(parts) = part_cads.as_ref() {
            validate_project_with_parts(&project, None, Some(parts))
        } else {
            validate_project(&project, None, loaded_cad.as_ref())
        };
        for diag in &val_report.diagnostics {
            match diag.severity {
                DiagnosticSeverity::Error => total_validation_errors += 1,
                DiagnosticSeverity::Warning => total_validation_warnings += 1,
            }
            violations.push(format!(
                "[{slug}] validate_project ({:?}) [{}]: {}",
                diag.severity, diag.scope, diag.message
            ));
        }

        // 2. Preset match summary (0 mismatches, 0 ops needing preset update)
        let preset_summary = project.preset_match_summary();
        if preset_summary.mismatched_count > 0 || preset_summary.needing_update_count > 0 {
            total_preset_mismatches += preset_summary.mismatched_count;
            total_preset_needing_update += preset_summary.needing_update_count;
            violations.push(format!(
                "[{slug}] preset_match_summary (mat={}): mismatched={}, needing_update={}, fallback={}, exact_or_auto={}/{}",
                project.effective_workpiece_material().id,
                preset_summary.mismatched_count,
                preset_summary.needing_update_count,
                preset_summary.family_fallback_count,
                preset_summary.exact_or_auto_count,
                preset_summary.ops_with_tools,
            ));
        }

        // 3. Setup machine limits (0 warnings across every setup)
        for (setup_idx, setup) in project.setups.iter().enumerate() {
            let setup_composed = part_cads.as_ref().map(|parts| {
                compose_setup_cad_document(&project, setup_idx, parts)
                    .unwrap_or_else(|e| {
                        panic!("sample '{slug}' compose setup {setup_idx} failed: {e}")
                    })
                    .doc
            });
            let cad_for_limits = setup_composed.as_ref().or(loaded_cad.as_ref());
            let lim_warns =
                validate_setup_machine_limits(&project, setup, &machine, cad_for_limits);
            for w in lim_warns {
                total_machine_limit_warnings += 1;
                violations.push(format!(
                    "[{slug}] machine_limits (setup {setup_idx} '{}', machine='{}'): {w}",
                    setup.name, machine.id
                ));
            }
        }

        // 4. Physics & Machinability Advisor (0 Warning | Critical findings)
        let cad_for_mach = composed_setup0_cad.as_ref().or(loaded_cad.as_ref());
        let mach_report = analyze_project_machinability(&project, &machine, cad_for_mach);
        for setup_rep in &mach_report.setups {
            for op_rep in &setup_rep.operations {
                if op_rep.suppressed {
                    continue;
                }
                for finding in &op_rep.findings {
                    if matches!(
                        finding.severity,
                        MachinabilitySeverity::Warning | MachinabilitySeverity::Critical
                    ) {
                        match finding.severity {
                            MachinabilitySeverity::Warning => total_machinability_warnings += 1,
                            MachinabilitySeverity::Critical => total_machinability_criticals += 1,
                            _ => {}
                        }
                        if finding.kind == MachinabilityCheckKind::PresetMaterialMismatch {
                            total_preset_material_mismatch_findings += 1;
                        }
                        violations.push(format!(
                            "[{slug}] machinability ({:?}/{:?}) [setup='{}' op='{}']: {} — {}",
                            finding.severity,
                            finding.kind,
                            setup_rep.setup_name,
                            op_rep.op_name,
                            finding.title,
                            finding.detail
                        ));
                    }
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "50-sample zero-warning audit found {} violation(s) \
         (val_err={total_validation_errors}, val_warn={total_validation_warnings}, \
         preset_mismatch={total_preset_mismatches}, preset_needs_update={total_preset_needing_update}, \
         machine_limit_warn={total_machine_limit_warnings}, \
         mach_warn={total_machinability_warnings}, mach_crit={total_machinability_criticals}, \
         preset_mat_mismatch_findings={total_preset_material_mismatch_findings}):\n{}",
        violations.len(),
        violations.join("\n")
    );
}
