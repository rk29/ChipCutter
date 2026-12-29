//! Project Creation, Cross-Directory Save As Path Normalization (`D8`), and Read-Only Filtered
//! Operation Generation (`D9`) 4-driver parity steps and pure read-only verifiers.

use std::path::Path;

use chip_cam::{FixedBoxZAlign, Operation, OperationKind, OperationStatus, StockConfig};
use chip_machines::builtin_carvera_machine;
use chip_math::ParamLength;
use chip_project::{
    ModelEntry, ProjectDocument, compute_sha256_hex, create_private_temp_extract_dir,
    resolve_model_path,
};
use chip_sketch::{
    BUILTIN_DEJAVU_SANS_BOLD_TTF, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer,
    SketchTextSpec, SvgImportOptions, TextHAlign, TextVAlign, import_svg_bytes,
};
use chip_tools::{CutterGeometry, ToolId, default_starter_tool_library};

use crate::{
    builders::geometry::build_block_step_and_doc_named,
    driver::models_persistence_commands_types::{
        ModelsPersistenceCommandOutcome, ModelsPersistenceCommandRequest, P58FilteredGenObs,
        P58PersistenceGenFaultObs, P58SaveAsObs,
    },
    registry::{StepError, StepRegistry},
    steps::params::PersistenceGenFault,
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // ── Given ────────────────────────────────────────────────────────────────────────────────────
    reg.given(
        "a project with a part model, a vector sketch asset, a custom TrueType font sketch, and unsorted embedded cutters",
        given_project_with_assets_and_unsorted_tools,
    );
    reg.given(
        "an independent facing operation with a flat-endmill cutter",
        given_independent_facing_op,
    );
    reg.given(
        "the setup has been renamed to an updated title",
        given_setup_renamed_for_undo,
    );
    reg.given(
        "the project has been saved to a sibling output directory via Save As",
        given_project_saved_as_for_undo,
    );

    // ── When ─────────────────────────────────────────────────────────────────────────────────────
    reg.when_template(
        "I create a new project for a rotary-capable machine with cylindrical stock {stock_len:VarNum} by {stock_diam:VarNum} mm",
        when_create_rotary_project,
    );
    reg.when_template(
        "I create a new project for a 3-axis machine with fixed-box stock {box_x:VarNum} by {box_y:VarNum} by {box_z:VarNum} mm",
        when_create_fixed_box_project,
    );
    reg.when(
        "I save the project to a sibling output directory via Save As",
        when_save_project_as_sibling_dir,
    );
    reg.when(
        "I run filtered toolpath generation targeting only the downstream rest machining operation",
        when_run_filtered_gen_downstream_rest,
    );
    reg.when_template(
        "I submit an invalid {fault:PersistenceGenFault} project creation or filtered generation request",
        when_submit_invalid_persistence_gen_fault,
    );

    // ── Then ─────────────────────────────────────────────────────────────────────────────────────
    reg.then(
        "the active project uses the rotary-capable machine profile",
        then_uses_rotary_machine,
    );
    reg.then(
        "the initial setup uses a 4th-axis rotary post-processor profile",
        then_uses_4axis_post_profile,
    );
    reg.then(
        "the initial setup rotary chuck dimensions match the machine profile",
        then_rotary_chuck_dims_match_machine,
    );
    reg.then(
        "the initial setup stock Z alignment uses the default origin policy",
        then_cylinder_stock_uses_default_origin_policy,
    );
    reg.then(
        "the active project uses the 3-axis machine profile",
        then_uses_3axis_machine,
    );
    reg.then_template(
        "the initial setup stock dimensions equal {box_x:VarNum} by {box_y:VarNum} by {box_z:VarNum} mm",
        then_fixed_box_stock_dims_equal,
    );
    reg.then(
        "the initial setup stock Z alignment uses the default top-aligned policy",
        then_fixed_box_top_aligned_z,
    );
    reg.then(
        "the saved project model path resolves relative to the new output directory",
        then_saved_model_path_resolves,
    );
    reg.then(
        "the saved sketch asset path resolves relative to the new output directory",
        then_saved_sketch_asset_path_resolves,
    );
    reg.then(
        "the saved custom TrueType font path resolves relative to the new output directory",
        then_saved_custom_font_path_resolves,
    );
    reg.then(
        "the saved project cutting tools are ordered deterministically by identifier",
        then_saved_tools_sorted_deterministically,
    );
    reg.then(
        "the targeted downstream rest machining operation has a generated toolpath",
        then_downstream_rest_has_toolpath,
    );
    reg.then(
        "its required upstream roughing pocket operation has a generated toolpath",
        then_upstream_roughing_has_toolpath,
    );
    reg.then(
        "the unrelated facing operation remains unsuppressed",
        then_unrelated_facing_unsuppressed,
    );
    reg.then(
        "the unrelated facing operation remains out of date without a generated toolpath",
        then_unrelated_facing_dirty_without_toolpath,
    );
    reg.then_template(
        "the project creation or filtered generation request is rejected with a {fault:PersistenceGenFault} error",
        then_persistence_gen_fault_rejected,
    );
    reg.then(
        "the setup name reverts to its original title",
        then_setup_name_reverts_to_original,
    );
}

// ── Given Implementations ────────────────────────────────────────────────────────────────────────

fn given_project_with_assets_and_unsorted_tools(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let base_dir = create_private_temp_extract_dir("bdd_p58_save_as")
        .map_err(|e| StepError::Execution(format!("create temp save-as dir: {e}")))?;
    let source_dir = base_dir.join("src_job");
    let assets_dir = source_dir.join("assets");
    std::fs::create_dir_all(&assets_dir)
        .map_err(|e| StepError::Execution(format!("create assets dir: {e}")))?;

    let (step_txt, doc) = build_block_step_and_doc_named("part_block.step", 60.0, 40.0, 15.0)?;
    let step_path = assets_dir.join("part_block.step");
    std::fs::write(&step_path, step_txt.as_bytes())
        .map_err(|e| StepError::Execution(format!("write part_block.step: {e}")))?;

    let svg_bytes = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="30mm" viewBox="0 0 40 30"><rect x="2" y="2" width="36" height="26"/></svg>"#;
    let svg_path = assets_dir.join("profile_logo.svg");
    std::fs::write(&svg_path, svg_bytes)
        .map_err(|e| StepError::Execution(format!("write profile_logo.svg: {e}")))?;

    let font_path = assets_dir.join("custom_shop_font.ttf");
    std::fs::write(&font_path, BUILTIN_DEJAVU_SANS_BOLD_TTF)
        .map_err(|e| StepError::Execution(format!("write custom_shop_font.ttf: {e}")))?;

    let mut project = ProjectDocument::new("Save As Normalization Job");
    project.models.push(ModelEntry::new(
        "model_1",
        "assets/part_block.step",
        compute_sha256_hex(step_txt.as_bytes()),
    ));

    let setup_id = project.setups[0].id.clone();
    let svg_rep = import_svg_bytes(
        svg_bytes,
        &SvgImportOptions {
            sketch_id: "sk_vec".to_string(),
            setup_id: setup_id.clone(),
            source_path: Some("assets/profile_logo.svg".to_string()),
            ..SvgImportOptions::default()
        },
    )
    .map_err(|e| StepError::Execution(format!("import_svg_bytes: {e}")))?;
    let mut vec_sketch = svg_rep.sketch;
    vec_sketch.name = "Vector Logo".to_string();
    project.sketches.push(vec_sketch);

    let mut font_sketch = SketchLayer::new("sk_font", "Engraved Label", setup_id);
    font_sketch.entities.push(SketchEntityEntry {
        id: "ent_txt_1".to_string(),
        name: "Shop Title".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "CHIP".to_string(),
            font: SketchFontSource::CustomFile {
                path: "assets/custom_shop_font.ttf".to_string(),
                sha256: compute_sha256_hex(BUILTIN_DEJAVU_SANS_BOLD_TTF),
                face_index: 0,
            },
            cap_height: ParamLength::from_mm(8.0),
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            h_align: TextHAlign::Center,
            v_align: TextVAlign::Baseline,
            letter_spacing: ParamLength::from_mm(0.0),
            line_spacing_factor: 1.2,
            rotation_deg: 0.0,
            mirror_x: false,
            arc_fit_tolerance_mm: 0.05,
        }),
    });
    project.sketches.push(font_sketch);

    // Intentionally insert tools in reverse/unsorted order with equal & distinct tool numbers.
    let mut starter = default_starter_tool_library().tools;
    starter.truncate(3);
    if starter.len() >= 3 {
        starter[0].id = ToolId("tool_z".to_string());
        starter[0].tool_number = 3;
        starter[1].id = ToolId("tool_a".to_string());
        starter[1].tool_number = 1;
        starter[2].id = ToolId("tool_m".to_string());
        starter[2].tool_number = 2;
    }
    project.tools = starter;

    world.cad_doc = Some(doc);
    world.install_project(project);
    world.set_primary_model_bytes("assets/part_block.step", step_txt.into_bytes());
    world.models_persistence_commands.save_as_source_dir = Some(source_dir);
    Ok(())
}

fn given_independent_facing_op(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let flat_id = project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .map(|t| t.id.clone());
    let mut face = Operation::new(
        "op_unrelated_face",
        "Unrelated Facing",
        OperationKind::Facing,
    );
    face.tool_id = flat_id;
    face.suppressed = false;
    face.runtime_status = OperationStatus::Dirty;
    let setup = project
        .setups
        .get_mut(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    setup.operations.push(face);
    Ok(())
}

fn given_setup_renamed_for_undo(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let orig_name = world
        .project_doc()
        .and_then(|p| p.setups.first())
        .map(|s| s.name.clone())
        .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
    let updated_name = "Updated Setup Title".to_string();
    world.models_persistence_commands.original_setup_name = Some(orig_name);
    world.models_persistence_commands.updated_setup_name = Some(updated_name.clone());
    let _ = world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::RenameSetup {
            setup_idx: 0,
            new_name: updated_name,
        },
    )?;
    world.models_persistence_commands.has_pending_undo = true;
    Ok(())
}

fn given_project_saved_as_for_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let base_dir = create_private_temp_extract_dir("bdd_p58_undo_save_as")
        .map_err(|e| StepError::Execution(format!("create undo save-as temp dir: {e}")))?;
    let source_dir = base_dir.join("src_job");
    let output_dir = base_dir.join("out_job");
    std::fs::create_dir_all(&source_dir)
        .map_err(|e| StepError::Execution(format!("create source_dir: {e}")))?;
    let _ = world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::SaveProjectAs {
            source_dir,
            output_dir,
            output_file_name: "saved_after_rename.chip.toml".to_string(),
        },
    )?;
    world.models_persistence_commands.has_pending_undo = true;
    Ok(())
}

// ── When Implementations ─────────────────────────────────────────────────────────────────────────

fn when_create_rotary_project(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let len_mm = args.var_num("stock_len")?;
    let diam_mm = args.var_num("stock_diam")?;
    match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::CreateNewProjectRotary {
            stock_len_mm: len_mm,
            stock_diam_mm: diam_mm,
        },
    )? {
        ModelsPersistenceCommandOutcome::NewProjectCreated { machine_id } => {
            world.models_persistence_commands.rotary_machine_id = Some(machine_id.clone());
            world.record_observation("rotary_machine_id", machine_id);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CreateNewProjectRotary outcome: {other:?}"
        ))),
    }
}

fn when_create_fixed_box_project(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let x_mm = args.var_num("box_x")?;
    let y_mm = args.var_num("box_y")?;
    let z_mm = args.var_num("box_z")?;
    match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::CreateNewProjectFixedBox {
            box_x_mm: x_mm,
            box_y_mm: y_mm,
            box_z_mm: z_mm,
        },
    )? {
        ModelsPersistenceCommandOutcome::NewProjectCreated { machine_id } => {
            world.models_persistence_commands.fixed_box_machine_id = Some(machine_id.clone());
            world.record_observation("fixed_box_machine_id", machine_id);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CreateNewProjectFixedBox outcome: {other:?}"
        ))),
    }
}

fn when_save_project_as_sibling_dir(world: &mut BddWorld) -> Result<(), StepError> {
    let source_dir = world
        .models_persistence_commands
        .save_as_source_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("save_as_source_dir".to_string()))?;
    let output_dir = source_dir
        .parent()
        .ok_or_else(|| StepError::Execution("source_dir has no parent".to_string()))?
        .join("sibling_out");
    match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::SaveProjectAs {
            source_dir,
            output_dir,
            output_file_name: "relocated_job.chip.toml".to_string(),
        },
    )? {
        ModelsPersistenceCommandOutcome::ProjectSavedAs(obs) => {
            world.record_observation(
                "saved_project_path",
                obs.saved_project_path.display().to_string(),
            );
            world.models_persistence_commands.save_as_obs = Some(*obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected SaveProjectAs outcome: {other:?}"
        ))),
    }
}

fn when_run_filtered_gen_downstream_rest(world: &mut BddWorld) -> Result<(), StepError> {
    let (upstream_id, target_id, unrelated_id) = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = project
            .setups
            .first()
            .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
        if setup.operations.len() < 3 {
            return Err(StepError::MissingState(format!(
                "expected 3 operations in setup 0 (rough, rest, face), found {}",
                setup.operations.len()
            )));
        }
        (
            setup.operations[0].id.clone(),
            setup.operations[1].id.clone(),
            setup.operations[2].id.clone(),
        )
    };
    match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::RunFilteredGeneration {
            target_op_id: target_id.clone(),
        },
    )? {
        ModelsPersistenceCommandOutcome::FilteredGenerationCompleted { generated_op_ids } => {
            world.record_observation("filtered_generated_ops", generated_op_ids.join(", "));
            world.models_persistence_commands.filtered_gen_obs = Some(P58FilteredGenObs {
                target_op_id: target_id,
                upstream_op_id: upstream_id,
                unrelated_op_id: unrelated_id,
                generated_op_ids,
            });
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected RunFilteredGeneration outcome: {other:?}"
        ))),
    }
}

fn when_submit_invalid_persistence_gen_fault(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fault = args.param::<PersistenceGenFault>("fault")?;
    match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::SubmitInvalidPersistenceGenFault { fault },
    )? {
        ModelsPersistenceCommandOutcome::PersistenceGenFaultObserved(obs) => {
            world.record_observation("persistence_gen_fault", fault.as_token());
            world.record_observation("persistence_gen_rejected", obs.rejected.to_string());
            world.models_persistence_commands.last_persistence_gen_fault = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected persistence/gen fault outcome: {other:?}"
        ))),
    }
}

// ── Pure Read-Only Verifiers (Negative-Tested in `p58_negative_tests.rs`) ────────────────────────

pub fn verify_uses_rotary_machine(project: &ProjectDocument) -> Result<(), StepError> {
    let expected = builtin_carvera_machine().id;
    if project.machine_id.as_deref() != Some(expected.as_str()) {
        return Err(StepError::Assertion(format!(
            "expected rotary-capable machine '{expected}', got {:?}",
            project.machine_id
        )));
    }
    Ok(())
}

pub fn verify_uses_4axis_post_profile(project: &ProjectDocument) -> Result<(), StepError> {
    let expected_post = builtin_carvera_machine()
        .rotary
        .and_then(|r| r.default_post_profile_4axis)
        .unwrap_or_else(|| "carvera_4axis".to_string());
    let actual = project
        .setups
        .first()
        .map(|s| s.post_profile.as_str())
        .unwrap_or("");
    if actual != expected_post {
        return Err(StepError::Assertion(format!(
            "expected 4-axis post profile '{expected_post}', got '{actual}'"
        )));
    }
    Ok(())
}

pub fn verify_rotary_chuck_dims_match_machine(project: &ProjectDocument) -> Result<(), StepError> {
    let rot_def = builtin_carvera_machine()
        .rotary
        .ok_or_else(|| StepError::Execution("carvera rotary definition missing".to_string()))?;
    let setup = project
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
    let d_err = (setup.rotary.chuck_diameter.value_mm - rot_def.chuck_diameter_mm).abs();
    let l_err = (setup.rotary.chuck_length.value_mm - rot_def.chuck_length_mm).abs();
    if d_err > 1e-3 || l_err > 1e-3 {
        return Err(StepError::Assertion(format!(
            "rotary chuck dims ({:.2} x {:.2}) do not match machine defaults ({:.2} x {:.2})",
            setup.rotary.chuck_diameter.value_mm,
            setup.rotary.chuck_length.value_mm,
            rot_def.chuck_diameter_mm,
            rot_def.chuck_length_mm
        )));
    }
    Ok(())
}

pub fn verify_cylinder_stock_default_origin(project: &ProjectDocument) -> Result<(), StepError> {
    let setup = project
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
    match &setup.stock {
        StockConfig::FixedCylinder {
            axial_top_offset, ..
        } if axial_top_offset.value_mm.abs() <= 1e-6 => Ok(()),
        other => Err(StepError::Assertion(format!(
            "expected FixedCylinder stock with default zero axial offset, got {other:?}"
        ))),
    }
}

pub fn verify_uses_3axis_machine(project: &ProjectDocument) -> Result<(), StepError> {
    if project.machine_id.as_deref() != Some("milo-1.5") {
        return Err(StepError::Assertion(format!(
            "expected 3-axis machine 'milo-1.5', got {:?}",
            project.machine_id
        )));
    }
    Ok(())
}

pub fn verify_fixed_box_stock_dims(
    project: &ProjectDocument,
    expected_x: f64,
    expected_y: f64,
    expected_z: f64,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
    match &setup.stock {
        StockConfig::FixedBox {
            width_x,
            depth_y,
            height_z,
            ..
        } => {
            if (width_x.value_mm - expected_x).abs() > 1e-3
                || (depth_y.value_mm - expected_y).abs() > 1e-3
                || (height_z.value_mm - expected_z).abs() > 1e-3
            {
                return Err(StepError::Assertion(format!(
                    "expected fixed-box stock ({expected_x:.3} x {expected_y:.3} x {expected_z:.3}), got ({:.3} x {:.3} x {:.3})",
                    width_x.value_mm, depth_y.value_mm, height_z.value_mm
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected FixedBox stock, got {other:?}"
        ))),
    }
}

pub fn verify_fixed_box_top_aligned_z(project: &ProjectDocument) -> Result<(), StepError> {
    let setup = project
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
    match &setup.stock {
        StockConfig::FixedBox {
            z_align: FixedBoxZAlign::OffsetFromTop { .. },
            ..
        } => Ok(()),
        StockConfig::FixedBox { z_align, .. } => Err(StepError::Assertion(format!(
            "expected default top-aligned OffsetFromTop policy, got {z_align:?}"
        ))),
        other => Err(StepError::Assertion(format!(
            "expected FixedBox stock, got {other:?}"
        ))),
    }
}

fn verify_relative_asset_resolves(
    output_dir: &Path,
    stored_path: &str,
    label: &str,
) -> Result<(), StepError> {
    if Path::new(stored_path).is_absolute() {
        return Err(StepError::Assertion(format!(
            "{label} path '{stored_path}' remained absolute instead of relative to output directory"
        )));
    }
    let resolved = resolve_model_path(Some(output_dir), stored_path);
    if !resolved.exists() {
        return Err(StepError::Assertion(format!(
            "normalized {label} path '{stored_path}' did not resolve to an existing file at '{}'",
            resolved.display()
        )));
    }
    Ok(())
}

pub fn verify_saved_model_path_resolves(obs: &P58SaveAsObs) -> Result<(), StepError> {
    let m = obs
        .reloaded_project
        .models
        .first()
        .ok_or_else(|| StepError::MissingState("reloaded primary model".to_string()))?;
    verify_relative_asset_resolves(&obs.output_dir, &m.path, "model")
}

pub fn verify_saved_sketch_asset_resolves(obs: &P58SaveAsObs) -> Result<(), StepError> {
    let asset = obs
        .reloaded_project
        .sketches
        .iter()
        .find_map(|s| s.source_asset.as_ref().map(|a| a.path.as_str()))
        .ok_or_else(|| StepError::MissingState("reloaded sketch source_asset".to_string()))?;
    verify_relative_asset_resolves(&obs.output_dir, asset, "sketch source_asset")
}

pub fn verify_saved_custom_font_resolves(obs: &P58SaveAsObs) -> Result<(), StepError> {
    let font_path = obs
        .reloaded_project
        .sketches
        .iter()
        .flat_map(|s| s.entities.iter())
        .find_map(|e| match &e.entity {
            SketchEntity::Text(txt) => match &txt.font {
                SketchFontSource::CustomFile { path, .. } => Some(path.as_str()),
                _ => None,
            },
            _ => None,
        })
        .ok_or_else(|| StepError::MissingState("reloaded custom font path".to_string()))?;
    verify_relative_asset_resolves(&obs.output_dir, font_path, "custom TrueType font")
}

pub fn verify_tools_ordered_deterministically(project: &ProjectDocument) -> Result<(), StepError> {
    if project.tools.len() < 2 {
        return Err(StepError::Assertion(
            "expected at least 2 tools to verify deterministic ordering".to_string(),
        ));
    }
    for win in project.tools.windows(2) {
        let key_a = (win[0].tool_number, &win[0].id);
        let key_b = (win[1].tool_number, &win[1].id);
        if key_a > key_b {
            return Err(StepError::Assertion(format!(
                "tools not deterministically sorted: ({}, '{}') preceded ({}, '{}')",
                win[0].tool_number, win[0].id.0, win[1].tool_number, win[1].id.0
            )));
        }
    }
    Ok(())
}

pub fn verify_op_generated(obs: &P58FilteredGenObs, op_id: &str) -> Result<(), StepError> {
    if !obs.generated_op_ids.iter().any(|id| id == op_id) {
        return Err(StepError::Assertion(format!(
            "expected operation '{op_id}' to have a generated toolpath; generated={:?}",
            obs.generated_op_ids
        )));
    }
    Ok(())
}

pub fn verify_unrelated_op_unsuppressed(
    project: &ProjectDocument,
    op_id: &str,
) -> Result<(), StepError> {
    let op = project
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
        .ok_or_else(|| StepError::MissingState(format!("unrelated op '{op_id}'")))?;
    if op.suppressed {
        return Err(StepError::Assertion(format!(
            "unrelated operation '{op_id}' was mutated to suppressed=true"
        )));
    }
    Ok(())
}

pub fn verify_unrelated_op_dirty_without_toolpath(
    project: &ProjectDocument,
    obs: &P58FilteredGenObs,
    op_id: &str,
) -> Result<(), StepError> {
    if obs.generated_op_ids.iter().any(|id| id == op_id) {
        return Err(StepError::Assertion(format!(
            "unrelated operation '{op_id}' should not have been generated"
        )));
    }
    let op = project
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == op_id))
        .ok_or_else(|| StepError::MissingState(format!("unrelated op '{op_id}'")))?;
    if op.runtime_status != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "expected unrelated operation '{op_id}' to remain Dirty, got {:?}",
            op.runtime_status
        )));
    }
    Ok(())
}

pub fn verify_persistence_gen_fault_rejected(
    obs: &P58PersistenceGenFaultObs,
    expected_fault: PersistenceGenFault,
) -> Result<(), StepError> {
    if obs.fault != expected_fault {
        return Err(StepError::Assertion(format!(
            "expected fault {:?}, recorded {:?}",
            expected_fault, obs.fault
        )));
    }
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "fault {:?} was not rejected",
            expected_fault
        )));
    }
    if obs.error_message.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "fault {:?} produced an empty error message",
            expected_fault
        )));
    }
    Ok(())
}

pub fn verify_setup_name_equals(
    project: &ProjectDocument,
    expected_name: &str,
) -> Result<(), StepError> {
    let actual = project
        .setups
        .first()
        .map(|s| s.name.as_str())
        .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
    if actual != expected_name {
        return Err(StepError::Assertion(format!(
            "expected setup name '{expected_name}', got '{actual}'"
        )));
    }
    Ok(())
}

// ── Then Step Bindings ───────────────────────────────────────────────────────────────────────────

fn then_uses_rotary_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_uses_rotary_machine(project)
}

fn then_uses_4axis_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_uses_4axis_post_profile(project)
}

fn then_rotary_chuck_dims_match_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_rotary_chuck_dims_match_machine(project)
}

fn then_cylinder_stock_uses_default_origin_policy(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_cylinder_stock_default_origin(project)
}

fn then_uses_3axis_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_uses_3axis_machine(project)
}

fn then_fixed_box_stock_dims_equal(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bx = args.var_num("box_x")?;
    let by = args.var_num("box_y")?;
    let bz = args.var_num("box_z")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_fixed_box_stock_dims(project, bx, by, bz)
}

fn then_fixed_box_top_aligned_z(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_fixed_box_top_aligned_z(project)
}

fn then_saved_model_path_resolves(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .models_persistence_commands
        .save_as_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("save_as_obs".to_string()))?;
    verify_saved_model_path_resolves(obs)
}

fn then_saved_sketch_asset_path_resolves(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .models_persistence_commands
        .save_as_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("save_as_obs".to_string()))?;
    verify_saved_sketch_asset_resolves(obs)
}

fn then_saved_custom_font_path_resolves(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .models_persistence_commands
        .save_as_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("save_as_obs".to_string()))?;
    verify_saved_custom_font_resolves(obs)
}

fn then_saved_tools_sorted_deterministically(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .models_persistence_commands
        .save_as_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("save_as_obs".to_string()))?;
    verify_tools_ordered_deterministically(&obs.reloaded_project)
}

fn then_downstream_rest_has_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .models_persistence_commands
        .filtered_gen_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("filtered_gen_obs".to_string()))?;
    verify_op_generated(obs, &obs.target_op_id)
}

fn then_upstream_roughing_has_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .models_persistence_commands
        .filtered_gen_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("filtered_gen_obs".to_string()))?;
    verify_op_generated(obs, &obs.upstream_op_id)
}

fn then_unrelated_facing_unsuppressed(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let obs = world
        .models_persistence_commands
        .filtered_gen_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("filtered_gen_obs".to_string()))?;
    verify_unrelated_op_unsuppressed(project, &obs.unrelated_op_id)
}

fn then_unrelated_facing_dirty_without_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let obs = world
        .models_persistence_commands
        .filtered_gen_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("filtered_gen_obs".to_string()))?;
    verify_unrelated_op_dirty_without_toolpath(project, obs, &obs.unrelated_op_id)
}

fn then_persistence_gen_fault_rejected(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fault = args.param::<PersistenceGenFault>("fault")?;
    let obs = world
        .models_persistence_commands
        .last_persistence_gen_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_persistence_gen_fault".to_string()))?;
    verify_persistence_gen_fault_rejected(obs, fault)
}

fn then_setup_name_reverts_to_original(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let orig = world
        .models_persistence_commands
        .original_setup_name
        .as_deref()
        .ok_or_else(|| StepError::MissingState("original_setup_name".to_string()))?;
    verify_setup_name_equals(project, orig)
}
