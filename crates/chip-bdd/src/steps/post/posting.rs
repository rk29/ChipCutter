//! Post-processor & ATC multi-tool G-code BDD steps.

use std::collections::BTreeSet;

use chip_cam::{HeightReference, HeightSpec, Operation, OperationKind, Setup, WorkOffsetSlot};
use chip_machines::{MachineToolChangeKind, builtin_machine_definitions};
use chip_post::{PostOutputFile, ToolChangeMode, resolve_post_profile};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex, generate_project_blocking};
use chip_tools::{CoolantMode, CuttingPreset, SurfaceSpeedPresetSpec, Tool};

use crate::{
    builders::tools::flat_endmill,
    driver::DriverPostRequest,
    registry::{StepError, StepRegistry},
    steps::{cad::build_parametric_plate_step, params::ToolChangePostTarget},
    world::{AtcPostState, BddWorld},
};

pub fn register(reg: &mut StepRegistry) {
    reg.given_param(
        "a project targeting {target:ToolChangePostTarget} profile",
        given_project_targeting_tool_change_profile,
    );
    reg.given(
        "a setup containing generated operations that use distinct tools",
        given_setup_with_distinct_tool_operations,
    );
    reg.when("I post G-code for the setup", when_post_gcode_for_setup);
    reg.when(
        "I post G-code for each configured post-processor",
        when_post_gcode_for_each_configured_post,
    );
    reg.when(
        "I attempt to post G-code for the setup",
        when_attempt_post_gcode_for_setup,
    );
    reg.then(
        "the posted G-code emits a valid ATC tool-change sequence referencing each generated tool number whenever the active tool changes",
        then_gcode_emits_valid_atc_tool_changes,
    );
}

fn given_project_targeting_tool_change_profile(
    world: &mut BddWorld,
    target: ToolChangePostTarget,
) -> Result<(), StepError> {
    match target {
        ToolChangePostTarget::AtcCapableMachine => given_project_targeting_atc_machine(world),
        ToolChangePostTarget::SplitByToolPostProcessor => {
            super::dialects_and_split::given_project_targeting_split_by_tool_post(world)
        }
    }
}

fn given_project_targeting_atc_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let atc_machines: Vec<_> = builtin_machine_definitions()
        .into_iter()
        .filter(|m| m.tool_change == MachineToolChangeKind::AutomaticAtc)
        .collect();
    let machine = world
        .rng
        .pick("atc_machine_id", &atc_machines)
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("no built-in AutomaticAtc machine profile found".to_string())
        })?;

    let post_profile = resolve_post_profile(&machine.default_post_profile, None).map_err(|e| {
        StepError::Execution(format!(
            "failed to resolve ATC post profile '{}': {e}",
            machine.default_post_profile
        ))
    })?;
    if post_profile.tool_change_mode != ToolChangeMode::M6 {
        return Err(StepError::Execution(format!(
            "machine '{}' default post profile '{}' is not ToolChangeMode::M6 ({:?})",
            machine.id, post_profile.id, post_profile.tool_change_mode
        )));
    }

    let lx = world.rng.f64_step("atc_plate_x_mm", 50.0, 80.0, 5.0);
    let ly = world.rng.f64_step("atc_plate_y_mm", 40.0, 60.0, 5.0);
    let lz = world.rng.f64_step("atc_plate_z_mm", 10.0, 16.0, 2.0);
    let step =
        build_parametric_plate_step("bdd_atc_part.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = crate::steps::common::load_step_doc("bdd_atc_part.step", step.as_bytes())?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("ATC Multi-Tool Project");
    project.machine_id = Some(machine.id.clone());
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_atc_part.step", &sha));

    let mut setup = Setup::new("setup_1", "Setup 1 — ATC Multi-Tool", WorkOffsetSlot::G54);
    setup.post_profile = post_profile.id.clone();
    setup.stock = crate::steps::common::relative_box_stock_z(2.0, 1.5, 0.0, lz + 1.5);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_atc_part.step", step.into_bytes());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.atc_post = Some(AtcPostState {
        machine_id: machine.id,
        post_profile_id: post_profile.id,
        expected_tool_sequence: Vec::new(),
    });
    Ok(())
}

fn make_atc_flat_endmill(tool_number: u32, diameter_mm: f64) -> Tool {
    flat_endmill(&format!("bdd_atc_t{tool_number}"), tool_number, diameter_mm)
        .name(format!("{diameter_mm:.2}mm Flat Endmill T{tool_number}"))
        .flutes(2)
        .flute_length(12.0)
        .stickout(24.0)
        .overall_length(45.0)
        .shank_diameter(3.175)
        .coolant(CoolantMode::AirBlast)
        .with_preset(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "atc_al",
            name: "Aluminum",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 140.0,
            chipload_mm_tooth: 0.015,
            default_stepdown_mm: 1.0,
            default_stepover_mm: diameter_mm * 0.45,
            coolant_override: Some(CoolantMode::AirBlast),
        }))
        .build()
}

fn given_setup_with_distinct_tool_operations(world: &mut BddWorld) -> Result<(), StepError> {
    let op_count = world.rng.usize_range("atc_operation_count", 2, 4);

    // Draw distinct tool numbers from [1..=12]
    let mut used_numbers = BTreeSet::new();
    let mut tool_numbers = Vec::with_capacity(op_count);
    for idx in 0..op_count {
        let mut candidate = world.rng.u32_range(&format!("atc_tool_num_{idx}"), 1, 12);
        while !used_numbers.insert(candidate) {
            candidate = (candidate % 12) + 1;
        }
        tool_numbers.push(candidate);
    }
    world
        .rng
        .record_param("atc_tool_sequence", format!("{tool_numbers:?}"));

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let mut ops = Vec::with_capacity(op_count);
    for (idx, &tnum) in tool_numbers.iter().enumerate() {
        let dia = 2.0 + (idx as f64) * 1.0;
        let tool = make_atc_flat_endmill(tnum, dia);
        project.ensure_tool_embedded(&tool);

        let mut op = Operation::new(
            format!("op_atc_{idx}"),
            format!("Face Pass {} (T{tnum})", idx + 1),
            OperationKind::Facing,
        );
        op.tool_id = Some(tool.id.clone());
        op.preset_id = tool.presets.first().map(|p| p.id.clone());
        // Step each facing pass slightly lower within the 1.5 mm top allowance
        let z_off = 1.5 - (idx as f64 + 1.0) * (1.5 / op_count as f64);
        op.heights.top = HeightSpec::new(HeightReference::ModelTop, z_off + 0.3);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, z_off);
        op.passes.multiple_depths = false;
        ops.push(op);
    }

    let setup = project
        .setups
        .get_mut(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations = ops;

    // Generate all toolpaths cleanly so the setup is ready to post
    let batch = generate_project_blocking(
        project,
        cad_doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "ATC toolpath generation errors: {:?}",
            batch.errors
        )));
    }

    if let Some(st) = world.atc_post.as_mut() {
        st.expected_tool_sequence = tool_numbers;
    }
    Ok(())
}

fn when_post_gcode_for_each_configured_post(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = crate::steps::fixture_plate::try_post_grbl_and_linuxcnc(world) {
        return res;
    }
    if let Some(res) = super::dialects_and_split::try_post_dialects(world) {
        return res;
    }
    if let Some(res) = super::thread_mill::try_post_thread_mill(world) {
        return res;
    }
    Err(StepError::MissingState(
        "configured post-processor pair".to_string(),
    ))
}

fn when_attempt_post_gcode_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    super::profile_guards::when_attempt_post_empty_and_unsafe(world)
}

fn when_post_gcode_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let setup = project
        .setups
        .get(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;

    let profile = resolve_post_profile(&setup.post_profile, None).map_err(|e| {
        StepError::Execution(format!(
            "resolve post profile '{}': {e}",
            setup.post_profile
        ))
    })?;

    let files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &profile,
            program_stem: "bdd_atc_job",
        })?
        .map_err(|e| StepError::Execution(format!("post_project_setup failed: {e}")))?;
    world.mark_driver_exercised();

    world.posted_files = files;
    Ok(())
}

/// Parses posted ATC G-code files and verifies a single unified file containing valid `T<n>` + `M6`
/// tool-change sequences in exact transition order matching `expected_tools`.
/// Exposed publicly for negative unit testing.
pub fn verify_atc_tool_change_sequences(
    files: &[PostOutputFile],
    expected_tools: &[u32],
) -> Result<(), StepError> {
    if files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "ATC post profile must emit a single multi-tool G-code file, got {} file(s)",
            files.len()
        )));
    }
    let content = &files[0].content;

    // Extract tool-change sequence from non-comment G-code lines (`T<n> M6` / `M6 T<n>` or adjacent `T<n>` then `M6`).
    let mut emitted_tools: Vec<u32> = Vec::new();
    let mut pending_t: Option<u32> = None;

    for raw_line in content.lines() {
        let line = strip_gcode_comments(raw_line).trim().to_ascii_uppercase();
        if line.is_empty() {
            continue;
        }
        let mut line_t: Option<u32> = None;
        let mut line_has_m6 = false;

        for token in line.split_whitespace() {
            if let Some(rest) = token.strip_prefix('T')
                && !rest.is_empty()
                && rest.chars().all(|c| c.is_ascii_digit())
                && let Ok(num) = rest.parse::<u32>()
            {
                line_t = Some(num);
            }
            if token == "M6" || token == "M06" {
                line_has_m6 = true;
            }
        }

        if let Some(t) = line_t {
            pending_t = Some(t);
        }
        if line_has_m6 {
            let Some(active_t) = line_t.or(pending_t) else {
                return Err(StepError::Assertion(format!(
                    "emitted M6 without a preceding/inline T<n> word on line: `{raw_line}`"
                )));
            };
            emitted_tools.push(active_t);
            pending_t = None;
        }
    }

    if emitted_tools != expected_tools {
        return Err(StepError::Assertion(format!(
            "ATC M6 tool-change sequence {emitted_tools:?} does not match expected generated tool sequence {expected_tools:?}"
        )));
    }
    Ok(())
}

fn strip_gcode_comments(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_paren = false;
    for ch in line.chars() {
        match ch {
            ';' if !in_paren => break,
            '(' => in_paren = true,
            ')' if in_paren => in_paren = false,
            _ if !in_paren => out.push(ch),
            _ => {}
        }
    }
    out
}

fn then_gcode_emits_valid_atc_tool_changes(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .atc_post
        .as_ref()
        .ok_or_else(|| StepError::MissingState("atc_post".to_string()))?;
    verify_atc_tool_change_sequences(&world.posted_files, &st.expected_tool_sequence)
}
