//! Phase 47 (`p47-m6`) BDD steps for `behavior/project/builtin_sample_zero_warnings.feature`
//! (2 scenarios, all 4 drivers: `InProcess`, `CLI`, `GUI`, `MCP`).

use chip_demos::SampleId;

use crate::{
    driver::nesting_patterns_types::P47SampleAuditRecord,
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

const HARDWOOD_SIGN_SAMPLES: &[SampleId] = &[
    SampleId::VCarveSignAndInlay,
    SampleId::SvgBadgeSign,
    SampleId::TutorialVCarveMedial,
    SampleId::TutorialVCarveInlay,
];

pub fn register(reg: &mut StepRegistry) {
    reg.when(
        "I open the built-in hardwood V-carve and badge sign sample projects",
        when_open_hardwood_sign_samples,
    );
    reg.then(
        "every opened hardwood sign sample resolves a hardwood workpiece material",
        then_verify_hardwood_sign_materials,
    );
    reg.then(
        "every opened built-in sample project reports zero validation warnings",
        then_verify_zero_validation_warnings,
    );
    reg.then(
        "every opened built-in sample project reports zero material mismatch warnings",
        then_verify_zero_material_mismatch_warnings,
    );
    reg.then(
        "every opened built-in sample project reports zero unintended machinability warnings",
        then_verify_zero_unintended_machinability_warnings,
    );
}

fn when_open_hardwood_sign_samples(world: &mut BddWorld) -> Result<(), StepError> {
    for &sample_id in HARDWOOD_SIGN_SAMPLES {
        let loaded = world.driver.load_builtin_sample(sample_id)?;
        world.mark_driver_exercised();
        world
            .project_state
            .p44_m4
            .opened_samples
            .push((sample_id, loaded));
    }
    Ok(())
}

/// Pure read-only verifier ensuring every opened hardwood sign sample resolves a hardwood workpiece material.
pub fn verify_hardwood_sign_materials(records: &[P47SampleAuditRecord]) -> Result<(), StepError> {
    if records.is_empty() {
        return Err(StepError::Assertion(
            "expected >= 1 audited hardwood sign sample, got 0".into(),
        ));
    }
    for rec in records {
        let id_lo = rec.workpiece_material_id.to_ascii_lowercase();
        let name_lo = rec.workpiece_material_name.to_ascii_lowercase();
        let is_wood = id_lo.contains("hardwood")
            || id_lo.contains("wood")
            || id_lo.contains("plywood")
            || name_lo.contains("hardwood")
            || name_lo.contains("wood");
        if !is_wood {
            return Err(StepError::Assertion(format!(
                "hardwood sign sample '{}' resolved non-hardwood material '{}' ('{}')",
                rec.slug, rec.workpiece_material_id, rec.workpiece_material_name
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier ensuring every opened sample has 0 validation errors, 0 validation warnings,
/// and 0 machine-limit warnings.
pub fn verify_samples_zero_validation_warnings(
    records: &[P47SampleAuditRecord],
) -> Result<(), StepError> {
    if records.is_empty() {
        return Err(StepError::Assertion(
            "expected >= 1 audited built-in sample, got 0".into(),
        ));
    }
    let mut errs = Vec::new();
    for rec in records {
        for e in &rec.validation_errors {
            errs.push(format!("[{}] validation error: {e}", rec.slug));
        }
        for w in &rec.validation_warnings {
            errs.push(format!("[{}] validation warning: {w}", rec.slug));
        }
        for mw in &rec.machine_limit_warnings {
            errs.push(format!("[{}] machine limit warning: {mw}", rec.slug));
        }
    }
    if !errs.is_empty() {
        return Err(StepError::Assertion(format!(
            "built-in sample validation warnings found ({}):\n{}",
            errs.len(),
            errs.join("\n")
        )));
    }
    Ok(())
}

/// Pure read-only verifier ensuring every opened sample has 0 preset material mismatch warnings and 0
/// operations needing preset updates.
pub fn verify_samples_zero_material_mismatches(
    records: &[P47SampleAuditRecord],
) -> Result<(), StepError> {
    if records.is_empty() {
        return Err(StepError::Assertion(
            "expected >= 1 audited built-in sample, got 0".into(),
        ));
    }
    let mut errs = Vec::new();
    for rec in records {
        if rec.preset_mismatched_count > 0 || rec.preset_needing_update_count > 0 {
            errs.push(format!(
                "[{}] preset_match_summary (mat='{}'): mismatched={}, needing_update={}",
                rec.slug,
                rec.workpiece_material_id,
                rec.preset_mismatched_count,
                rec.preset_needing_update_count
            ));
        }
        for mm in &rec.material_mismatch_findings {
            errs.push(format!("[{}] material mismatch finding: {mm}", rec.slug));
        }
    }
    if !errs.is_empty() {
        return Err(StepError::Assertion(format!(
            "built-in sample material mismatch warnings found ({}):\n{}",
            errs.len(),
            errs.join("\n")
        )));
    }
    Ok(())
}

/// Pure read-only verifier ensuring every opened sample has 0 machinability Warning or Critical findings.
pub fn verify_samples_zero_machinability_warnings(
    records: &[P47SampleAuditRecord],
) -> Result<(), StepError> {
    if records.is_empty() {
        return Err(StepError::Assertion(
            "expected >= 1 audited built-in sample, got 0".into(),
        ));
    }
    let mut errs = Vec::new();
    for rec in records {
        for w in &rec.machinability_warnings {
            errs.push(format!("[{}] machinability warning: {w}", rec.slug));
        }
        for c in &rec.machinability_criticals {
            errs.push(format!("[{}] machinability critical: {c}", rec.slug));
        }
    }
    if !errs.is_empty() {
        return Err(StepError::Assertion(format!(
            "built-in sample machinability warnings found ({}):\n{}",
            errs.len(),
            errs.join("\n")
        )));
    }
    Ok(())
}

fn then_verify_hardwood_sign_materials(world: &mut BddWorld) -> Result<(), StepError> {
    verify_hardwood_sign_materials(&world.nesting_patterns.sample_audit_records)
}

fn then_verify_zero_validation_warnings(world: &mut BddWorld) -> Result<(), StepError> {
    verify_samples_zero_validation_warnings(&world.nesting_patterns.sample_audit_records)
}

fn then_verify_zero_material_mismatch_warnings(world: &mut BddWorld) -> Result<(), StepError> {
    verify_samples_zero_material_mismatches(&world.nesting_patterns.sample_audit_records)
}

fn then_verify_zero_unintended_machinability_warnings(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_samples_zero_machinability_warnings(&world.nesting_patterns.sample_audit_records)
}
