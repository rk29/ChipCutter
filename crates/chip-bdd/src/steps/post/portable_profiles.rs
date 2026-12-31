//! BDD steps for machine preamble/postamble overrides, post-switch divergence handling,
//! unambiguous portable profile references, profile precedence, and transitive `.chipz`
//! archiving (`behavior/post/machine_preamble_and_portable_profile_refs.feature`).

use std::path::PathBuf;

use chip_cad::CadDocument;
use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, HeightReference, HeightSpec, Operation, OperationKind,
    OperationStatus, StockConfig,
};
use chip_machines::{clone_machine_definition, resolve_machine_definition, save_user_machine_in};
use chip_math::ParamLength;
use chip_post::{
    CommentStyle, PostOutputFile, PostProfile, clone_post_profile, export_post_profile_to_path,
    resolve_post_profile, save_user_post_profile_in,
};
use chip_project::{
    MachineRef, PostProfileRef, PreambleSource, ProjectDocument, TempExtractGuard,
    create_private_temp_extract_dir, export_chipz_bundle,
};
use chip_tools::{CoolantMode, CuttingPreset, SurfaceSpeedPresetSpec};

use crate::{
    builders::tools::flat_endmill,
    driver::portable_profiles_types::{
        ChipzPackObs, ChipzUnpackPostObs, ChipzUnsafeUnpackObs, MachinePostSwitchObs,
        MachinePreambleInspectObs, MachinePreambleMutationObs, PortablePostObs,
        PortableProfilesOutcome, PortableProfilesRequest, ProfilePrecedenceObs,
        ProfileRefRejectObs,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        AmbiguousProfileRefSurface, MissingExternalProfileKind, PreambleDivergencePolicy,
        ProfileRefBoundaryFault,
    },
    world::BddWorld,
};

/// Scenario-scoped state for portable profile references and machine preamble/postamble scenarios.
#[derive(Default)]
pub struct PortableProfilesState {
    pub temp_guard: Option<TempExtractGuard>,
    pub config_root: Option<PathBuf>,
    pub work_dir: Option<PathBuf>,
    pub project_path: Option<PathBuf>,
    pub payload_path: Option<PathBuf>,
    pub archive_path: Option<PathBuf>,
    pub custom_machine_id: String,
    pub custom_machine_setup_active: bool,
    pub initial_post_id: String,
    pub alternate_post_id: String,
    pub custom_header: Vec<String>,
    pub custom_footer: Vec<String>,
    pub expected_portable_machine_id: String,
    pub expected_portable_post_id: String,
    pub expected_portable_preamble_token: String,
    pub expected_portable_dialect_comment_prefix: String,
    pub precedence_custom_post_id: String,
    pub precedence_project_decimals: usize,
    pub precedence_project_name: String,
    pub active_ambiguous_surface: Option<AmbiguousProfileRefSurface>,
    pub active_boundary_fault: Option<ProfileRefBoundaryFault>,
    pub active_missing_kind: Option<MissingExternalProfileKind>,
    pub inspect_obs: Option<MachinePreambleInspectObs>,
    pub mutation_obs: Option<MachinePreambleMutationObs>,
    pub switch_obs: Option<MachinePostSwitchObs>,
    pub portable_post_obs: Option<PortablePostObs>,
    pub reject_obs: Option<ProfileRefRejectObs>,
    pub precedence_obs: Option<ProfilePrecedenceObs>,
    pub pack_obs: Option<ChipzPackObs>,
    pub unpack_post_obs: Option<ChipzUnpackPostObs>,
    pub unsafe_unpack_obs: Option<ChipzUnsafeUnpackObs>,
}

impl PortableProfilesState {
    /// Clones pure-data state for prefix snapshotting, returning `None` while RAII temp dirs exist.
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.temp_guard.is_some() {
            return None;
        }
        Some(Self {
            temp_guard: None,
            config_root: self.config_root.clone(),
            work_dir: self.work_dir.clone(),
            project_path: self.project_path.clone(),
            payload_path: self.payload_path.clone(),
            archive_path: self.archive_path.clone(),
            custom_machine_id: self.custom_machine_id.clone(),
            custom_machine_setup_active: self.custom_machine_setup_active,
            initial_post_id: self.initial_post_id.clone(),
            alternate_post_id: self.alternate_post_id.clone(),
            custom_header: self.custom_header.clone(),
            custom_footer: self.custom_footer.clone(),
            expected_portable_machine_id: self.expected_portable_machine_id.clone(),
            expected_portable_post_id: self.expected_portable_post_id.clone(),
            expected_portable_preamble_token: self.expected_portable_preamble_token.clone(),
            expected_portable_dialect_comment_prefix: self
                .expected_portable_dialect_comment_prefix
                .clone(),
            precedence_custom_post_id: self.precedence_custom_post_id.clone(),
            precedence_project_decimals: self.precedence_project_decimals,
            precedence_project_name: self.precedence_project_name.clone(),
            active_ambiguous_surface: self.active_ambiguous_surface,
            active_boundary_fault: self.active_boundary_fault,
            active_missing_kind: self.active_missing_kind,
            inspect_obs: self.inspect_obs.clone(),
            mutation_obs: self.mutation_obs.clone(),
            switch_obs: self.switch_obs.clone(),
            portable_post_obs: self.portable_post_obs.clone(),
            reject_obs: self.reject_obs.clone(),
            precedence_obs: self.precedence_obs.clone(),
            pack_obs: self.pack_obs.clone(),
            unpack_post_obs: self.unpack_post_obs.clone(),
            unsafe_unpack_obs: self.unsafe_unpack_obs.clone(),
        })
    }
}

pub fn register(reg: &mut StepRegistry) {
    // ── Machine preamble / postamble inspection & override lifecycle ─────────────────────────
    reg.when(
        "I inspect the effective preamble and postamble of the machine profile",
        when_inspect_machine_preamble,
    );
    reg.then(
        "the reported preamble and postamble match the default post-processor preset lines",
        then_reported_preamble_matches_default_post,
    );
    reg.then(
        "the preamble and postamble source is reported as inherited-from-post",
        then_preamble_source_is_inherited,
    );

    reg.given(
        "a custom machine profile with customized preamble and postamble G-code lines",
        |world| given_custom_machine_profile(world, true),
    );
    reg.given(
        "a custom machine profile whose preamble and postamble inherit from its current post-processor",
        |world| given_custom_machine_profile(world, false),
    );
    reg.given(
        "a pure-2d setup assigned to that custom machine with a facing operation",
        given_pure_2d_setup_for_custom_machine,
    );
    reg.when(
        "I reset the custom machine preamble and postamble to post defaults",
        when_reset_custom_machine_preamble,
    );
    reg.when(
        "I attempt to set custom preamble and postamble lines on the built-in machine profile",
        when_attempt_set_builtin_machine_preamble,
    );
    reg.then(
        "the emitted G-code program starts with the custom machine preamble lines",
        then_emitted_gcode_starts_with_custom_preamble,
    );
    reg.then(
        "the emitted G-code program ends with the custom machine postamble lines",
        then_emitted_gcode_ends_with_custom_postamble,
    );
    reg.then(
        "the machine profile update is rejected as built-in-read-only",
        then_machine_update_rejected_builtin_ro,
    );

    // ── Post-processor switching & divergence policy ─────────────────────────────────────────
    reg.when(
        "I switch the custom machine default post-processor to an alternate post-processor preset",
        |world| when_switch_custom_machine_post(world, None),
    );
    reg.when(
        "I switch the custom machine default post-processor without a divergence policy",
        |world| when_switch_custom_machine_post(world, None),
    );
    reg.when_param(
        "I switch the custom machine default post-processor with {policy:PreambleDivergencePolicy} divergence policy",
        |world, policy: PreambleDivergencePolicy| when_switch_custom_machine_post(world, Some(policy)),
    );
    reg.then(
        "the custom machine default post-processor updates to the alternate preset",
        then_default_post_updated_to_alternate,
    );
    reg.then(
        "the reported preamble and postamble match the alternate post-processor preset lines",
        then_reported_preamble_matches_alternate_post,
    );
    reg.then(
        "the machine switch reports a preamble-postamble-divergence confirmation requirement",
        then_switch_reports_divergence_confirmation,
    );
    reg.then(
        "the custom machine retains its previous default post-processor and custom G-code lines",
        then_switch_retains_previous_post_and_custom_lines,
    );
    reg.then_param(
        "the effective preamble and postamble match the {policy:PreambleDivergencePolicy} divergence outcome",
        then_effective_preamble_matches_policy_outcome,
    );

    // ── Explicit post override bypassing machine preamble ────────────────────────────────────
    reg.when(
        "I post G-code using an explicit alternate post-processor override",
        when_post_with_explicit_alternate_override,
    );
    reg.then(
        "the emitted G-code program uses the alternate post-processor preamble lines",
        then_emitted_gcode_uses_alternate_preamble,
    );
    reg.then(
        "the emitted G-code program omits the custom machine preamble override lines",
        then_emitted_gcode_omits_custom_preamble,
    );

    // ── Portable shop directory with linked external machine & post files ────────────────────
    reg.given(
        "a portable project directory linking an external machine file and an external post-processor file",
        given_portable_project_directory,
    );
    reg.when(
        "I load the portable project and post G-code for the setup",
        when_load_and_post_portable_project,
    );
    reg.then(
        "the loaded project resolves the external machine file definition",
        then_loaded_project_resolves_external_machine,
    );
    reg.then(
        "the emitted G-code program uses the linked external post-processor dialect and custom preamble",
        then_emitted_gcode_uses_portable_dialect_and_preamble,
    );

    // ── Ambiguous dual preset ID + file reference rejections ─────────────────────────────────
    reg.given_param(
        "a configuration specifying both a preset identifier and an external file path for {surface:AmbiguousProfileRefSurface}",
        given_ambiguous_surface_config,
    );
    reg.when_param(
        "I validate or execute the {surface:AmbiguousProfileRefSurface} reference configuration",
        when_validate_ambiguous_surface,
    );
    reg.then(
        "the reference configuration is rejected with an ambiguous-profile-reference error",
        then_rejected_with_ambiguous_error,
    );

    // ── Preset ID vs file path boundary fault rejections ─────────────────────────────────────
    reg.given_param(
        "a profile reference payload with {fault:ProfileRefBoundaryFault}",
        given_boundary_fault_payload,
    );
    reg.when(
        "I validate the profile reference payload",
        when_validate_boundary_fault_payload,
    );
    reg.then_param(
        "the profile reference validation is rejected with a {fault:ProfileRefBoundaryFault} error",
        then_rejected_with_boundary_fault,
    );

    // ── Missing external machine/post file rejections ────────────────────────────────────────
    reg.given_param(
        "a project referencing a missing external {kind:MissingExternalProfileKind} file path",
        given_missing_external_profile_project,
    );
    reg.when(
        "I load and resolve profiles for the project",
        when_load_and_resolve_missing_profile,
    );
    reg.then_param(
        "profile resolution fails with a missing-external-profile-file error for {kind:MissingExternalProfileKind}",
        then_missing_external_profile_error,
    );

    // ── Precedence: ProjectOrBundle > UserConfig > BuiltIn ───────────────────────────────────
    reg.given(
        "a custom profile present in both user config and the project directory with distinct settings",
        given_precedence_dual_profiles,
    );
    reg.when(
        "I resolve the custom profile from the project directory",
        when_resolve_custom_profile_precedence,
    );
    reg.then(
        "the resolved custom profile uses the project-local profile settings",
        then_resolved_custom_uses_project_local,
    );
    reg.then(
        "built-in presets with reserved identifiers remain unmodified",
        then_builtins_remain_unmodified,
    );

    // ── Transitive `.chipz` pack, isolated unpack & post, and zip-slip rejection ────────────
    reg.when(
        "I pack the portable project into a chipz archive",
        when_pack_portable_project,
    );
    reg.then(
        "the chipz archive contains the embedded machine definition file under machines",
        then_chipz_contains_machine_file,
    );
    reg.then(
        "the chipz archive contains the transitively embedded post-processor file under posts",
        then_chipz_contains_post_file,
    );
    reg.given(
        "a packed chipz archive containing transitive external machine and post-processor files",
        given_packed_transitive_chipz,
    );
    reg.when(
        "I unpack the chipz archive in an isolated directory and post G-code",
        when_unpack_and_post_chipz,
    );
    reg.then(
        "the unpacked project resolves both the embedded machine file and embedded post-processor file",
        then_unpacked_resolves_both_embedded_files,
    );
    reg.then(
        "the emitted G-code program matches the portable custom preamble and post-processor dialect",
        then_unpacked_gcode_matches_portable_preamble_and_dialect,
    );
    reg.given(
        "a tampered chipz archive whose machine reference escapes the archive root via parent traversal",
        given_tampered_chipz_zip_slip,
    );
    reg.when(
        "I attempt to unpack the tampered chipz archive",
        when_attempt_unpack_tampered_chipz,
    );
    reg.then(
        "archive unpacking is rejected with an unsafe-entry-path error",
        then_unpack_rejected_unsafe_entry_path,
    );
}

// ── Shared helpers & posting hook ────────────────────────────────────────────────────────────────

fn make_pure_2d_facing_project(name: &str, stock_x: f64, stock_y: f64) -> ProjectDocument {
    let mut proj = ProjectDocument::new(name);
    let tool = flat_endmill("bdd_portable_t1", 1, 6.0)
        .name("6mm Flat Endmill")
        .flutes(2)
        .flute_length(18.0)
        .stickout(28.0)
        .overall_length(50.0)
        .shank_diameter(6.0)
        .coolant(CoolantMode::AirBlast)
        .with_preset(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al6061",
            name: "Aluminum 6061",
            material: "Aluminum 6061-T6",
            diameter_mm: 6.0,
            flutes: 2,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: 1.0,
            default_stepover_mm: 3.0,
            coolant_override: Some(CoolantMode::AirBlast),
        }))
        .build();
    let tid = tool.id.clone();
    proj.ensure_tool_embedded(&tool);
    proj.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_x),
        depth_y: ParamLength::from_mm(stock_y),
        height_z: ParamLength::from_mm(10.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    let mut op = Operation::new("op_face_1", "Face Top", OperationKind::Facing);
    op.tool_id = Some(tid);
    op.preset_id = Some("al6061".to_string());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -0.5);
    op.passes.multiple_depths = false;
    op.runtime_status = OperationStatus::Dirty;
    proj.setups[0].operations.push(op);
    let setup_id = proj.setups[0].id.clone();
    proj.sketches.push(chip_sketch::SketchLayer::new(
        "sk_stock_ref",
        "Stock Reference",
        &setup_id,
    ));
    proj
}

/// Invoked by `steps::post::posting::when_post_gcode_for_setup` when the active scenario uses
/// a custom machine in an isolated `config_root`.
pub(crate) fn when_post_custom_machine_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let cfg = require_state!(world.post_state.portable.config_root.clone(), "config_root");
    let project = require_state!(world.project_doc().cloned(), "project");
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::PostCustomMachineSetup {
            config_root: cfg,
            project: Box::new(project),
            setup_idx: world.active_setup_idx,
            explicit_override_post_id: None,
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::PortablePost(obs) = out else {
        return Err(StepError::Execution(
            "unexpected driver outcome".to_string(),
        ));
    };
    world.posted_files = obs.posted_files.clone();
    world.post_state.portable.portable_post_obs = Some(obs);
    Ok(())
}

// ── Given builders ───────────────────────────────────────────────────────────────────────────────

fn given_custom_machine_profile(world: &mut BddWorld, customized: bool) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("portable_custom_mach_suffix", 100, 999);
    let root = create_private_temp_extract_dir("bdd_portable_custom_mach")
        .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
    let mdir = root.join("machines");
    std::fs::create_dir_all(&mdir)
        .map_err(|e| StepError::Execution(format!("create machines dir: {e}")))?;

    let base = resolve_machine_definition("generic", None)
        .map_err(|e| StepError::Execution(format!("resolve generic machine: {e}")))?;
    let custom_id = format!("shop-mill-{suffix}");
    let mut custom = clone_machine_definition(&base, &custom_id, format!("Shop Mill {suffix}"))
        .map_err(|e| StepError::Execution(format!("clone machine: {e}")))?;
    custom.default_post_profile = "grbl".to_string();
    custom.default_post_profile_file = None;

    let custom_hdr = vec![
        "G90 G94 G17".to_string(),
        format!("( SHOP PREAMBLE {suffix} )"),
        "M7".to_string(),
    ];
    let custom_ftr = vec![
        "M9".to_string(),
        format!("( SHOP POSTAMBLE {suffix} )"),
        "M30".to_string(),
    ];
    if customized {
        custom.program_header_override = Some(custom_hdr.clone());
        custom.program_footer_override = Some(custom_ftr.clone());
    } else {
        custom.program_header_override = None;
        custom.program_footer_override = None;
    }
    save_user_machine_in(&custom, &mdir)
        .map_err(|e| StepError::Execution(format!("save custom machine: {e}")))?;

    let p = &mut world.post_state.portable;
    p.temp_guard = Some(TempExtractGuard::new(root.clone()));
    p.config_root = Some(root);
    p.custom_machine_id = custom_id;
    p.initial_post_id = "grbl".to_string();
    p.alternate_post_id = "linuxcnc".to_string();
    p.custom_header = custom_hdr;
    p.custom_footer = custom_ftr;
    Ok(())
}

fn given_pure_2d_setup_for_custom_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_x = world.rng.f64_step("custom_mach_stock_x", 40.0, 80.0, 10.0);
    let stock_y = world.rng.f64_step("custom_mach_stock_y", 30.0, 60.0, 10.0);
    let custom_id = world.post_state.portable.custom_machine_id.clone();
    let mut proj = make_pure_2d_facing_project("Custom Machine Preamble Job", stock_x, stock_y);
    proj.set_machine_ref(Some(MachineRef::PresetId(custom_id)))
        .map_err(|e| StepError::Execution(format!("set machine ref: {e}")))?;
    proj.setups[0].post_profile.clear();
    proj.setups[0].post_profile_file = None;

    world.cad_doc = Some(CadDocument::empty());
    world.install_project(proj);
    world.active_setup_idx = 0;
    world.post_state.portable.custom_machine_setup_active = true;
    Ok(())
}

fn given_portable_project_directory(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("portable_dir_suffix", 100, 999);
    let stock_x = world.rng.f64_step("portable_stock_x", 40.0, 80.0, 10.0);
    let stock_y = world.rng.f64_step("portable_stock_y", 30.0, 60.0, 10.0);
    let root = create_private_temp_extract_dir("bdd_portable_shop")
        .map_err(|e| StepError::Execution(format!("create portable dir: {e}")))?;
    let shop_dir = root.join("shop_job");
    std::fs::create_dir_all(shop_dir.join("machines"))
        .map_err(|e| StepError::Execution(format!("create machines dir: {e}")))?;
    std::fs::create_dir_all(shop_dir.join("posts"))
        .map_err(|e| StepError::Execution(format!("create posts dir: {e}")))?;

    let post_id = format!("shop_semi_post_{suffix}");
    let mach_id = format!("shop-portable-mill-{suffix}");
    let preamble_token = format!("; PORTABLE CUSTOM PREAMBLE {suffix}");

    let base_post = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl: {e}")))?;
    let mut custom_post =
        clone_post_profile(&base_post, &post_id, format!("Shop Semi Post {suffix}"))
            .map_err(|e| StepError::Execution(format!("clone post: {e}")))?;
    custom_post.comment_style = CommentStyle::Semicolon;
    custom_post.program_header = vec!["G90 G94 G17".to_string(), "; BASE POST HEADER".to_string()];
    custom_post.program_footer = vec!["M5".to_string(), "M30".to_string()];
    let post_path = shop_dir.join(format!("posts/{post_id}.post.toml"));
    export_post_profile_to_path(&custom_post, &post_path)
        .map_err(|e| StepError::Execution(format!("write portable post: {e}")))?;

    let base_mach = resolve_machine_definition("generic", None)
        .map_err(|e| StepError::Execution(format!("resolve generic: {e}")))?;
    let mut custom_mach =
        clone_machine_definition(&base_mach, &mach_id, format!("Shop Portable Mill {suffix}"))
            .map_err(|e| StepError::Execution(format!("clone machine: {e}")))?;
    custom_mach
        .set_default_post_profile_ref(PostProfileRef::File(format!(
            "../posts/{post_id}.post.toml"
        )))
        .map_err(|e| StepError::Execution(format!("set machine default post file: {e}")))?;
    custom_mach.program_header_override = Some(vec!["G90 G17".to_string(), preamble_token.clone()]);
    custom_mach.program_footer_override = Some(vec![
        "; PORTABLE CUSTOM FOOTER".to_string(),
        "M30".to_string(),
    ]);
    let mach_path = shop_dir.join(format!("machines/{mach_id}.machine.toml"));
    custom_mach
        .save_to_path(&mach_path)
        .map_err(|e| StepError::Execution(format!("write portable machine: {e}")))?;

    let mut proj = make_pure_2d_facing_project("Portable Shop Project", stock_x, stock_y);
    proj.set_machine_ref(Some(MachineRef::File(format!(
        "machines/{mach_id}.machine.toml"
    ))))
    .map_err(|e| StepError::Execution(format!("set project machine_file: {e}")))?;
    proj.setups[0].post_profile.clear();
    proj.setups[0].post_profile_file = None;
    let proj_path = shop_dir.join("portable_job.chip.toml");
    proj.save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save portable project: {e}")))?;

    let p = &mut world.post_state.portable;
    p.temp_guard = Some(TempExtractGuard::new(root.clone()));
    p.work_dir = Some(root);
    p.project_path = Some(proj_path);
    p.expected_portable_machine_id = mach_id;
    p.expected_portable_post_id = post_id;
    p.expected_portable_preamble_token = preamble_token;
    p.expected_portable_dialect_comment_prefix = ";".to_string();
    Ok(())
}

fn given_ambiguous_surface_config(
    world: &mut BddWorld,
    surface: AmbiguousProfileRefSurface,
) -> Result<(), StepError> {
    let root = create_private_temp_extract_dir("bdd_ambig_profile_ref")
        .map_err(|e| StepError::Execution(format!("create ambig temp dir: {e}")))?;
    let payload_path = match surface {
        AmbiguousProfileRefSurface::ProjectMachineToml => {
            let p = root.join("ambig_machine.chip.toml");
            let base = ProjectDocument::new("Ambig Machine")
                .to_toml_string()
                .map_err(|e| StepError::Execution(format!("serialize base: {e}")))?;
            let content = format!(
                "machine_id = \"generic\"\nmachine_file = \"machines/shop.machine.toml\"\n{base}"
            );
            std::fs::write(&p, content)
                .map_err(|e| StepError::Execution(format!("write ambig project: {e}")))?;
            Some(p)
        }
        AmbiguousProfileRefSurface::SetupPostToml => {
            let p = root.join("ambig_setup_post.chip.toml");
            let mut doc = ProjectDocument::new("Ambig Setup Post");
            doc.setups[0].post_profile = "grbl".to_string();
            let raw = doc
                .to_toml_string()
                .map_err(|e| StepError::Execution(format!("serialize setup doc: {e}")))?;
            let mutated = raw.replacen(
                "post_profile = \"grbl\"",
                "post_profile = \"grbl\"\npost_profile_file = \"posts/custom.post.toml\"",
                1,
            );
            std::fs::write(&p, mutated)
                .map_err(|e| StepError::Execution(format!("write ambig setup: {e}")))?;
            Some(p)
        }
        AmbiguousProfileRefSurface::MachineDefaultPostToml => {
            let p = root.join("ambig_default_post.machine.toml");
            let base = resolve_machine_definition("generic", None)
                .map_err(|e| StepError::Execution(format!("resolve generic: {e}")))?;
            let mut custom = clone_machine_definition(&base, "ambig-mach", "Ambig Mach")
                .map_err(|e| StepError::Execution(format!("clone generic: {e}")))?;
            custom.default_post_profile = "grbl".to_string();
            let raw = custom
                .to_toml_string()
                .map_err(|e| StepError::Execution(format!("serialize mach: {e}")))?;
            let content = format!("default_post_profile_file = \"posts/custom.post.toml\"\n{raw}");
            std::fs::write(&p, content)
                .map_err(|e| StepError::Execution(format!("write ambig mach: {e}")))?;
            Some(p)
        }
        AmbiguousProfileRefSurface::MachineRotaryPostToml => {
            let p = root.join("ambig_rotary_post.machine.toml");
            let base = resolve_machine_definition("generic", None)
                .map_err(|e| StepError::Execution(format!("resolve generic: {e}")))?;
            let custom = clone_machine_definition(&base, "ambig-rotary", "Ambig Rotary")
                .map_err(|e| StepError::Execution(format!("clone generic: {e}")))?;
            let raw = custom
                .to_toml_string()
                .map_err(|e| StepError::Execution(format!("serialize mach: {e}")))?;
            let mutated = raw.replacen(
                "default_post_profile_4axis = \"linuxcnc_4axis\"",
                "default_post_profile_4axis = \"linuxcnc_4axis\"\ndefault_post_profile_4axis_file = \"posts/rotary.post.toml\"",
                1,
            );
            std::fs::write(&p, mutated)
                .map_err(|e| StepError::Execution(format!("write ambig rotary mach: {e}")))?;
            Some(p)
        }
        AmbiguousProfileRefSurface::CliMutuallyExclusive
        | AmbiguousProfileRefSurface::McpMutuallyExclusive => None,
    };

    let p = &mut world.post_state.portable;
    p.temp_guard = Some(TempExtractGuard::new(root.clone()));
    p.work_dir = Some(root);
    p.payload_path = payload_path;
    p.active_ambiguous_surface = Some(surface);
    Ok(())
}

fn given_boundary_fault_payload(
    world: &mut BddWorld,
    fault: ProfileRefBoundaryFault,
) -> Result<(), StepError> {
    let root = create_private_temp_extract_dir("bdd_boundary_fault")
        .map_err(|e| StepError::Execution(format!("create boundary temp dir: {e}")))?;
    let p = root.join("fault.chip.toml");
    let base_doc = ProjectDocument::new("Boundary Fault Project");
    let raw = base_doc
        .to_toml_string()
        .map_err(|e| StepError::Execution(format!("serialize base: {e}")))?;
    let content = match fault {
        ProfileRefBoundaryFault::PathInPresetId => {
            format!("machine_id = \"machines/custom.machine.toml\"\n{raw}")
        }
        ProfileRefBoundaryFault::WrongExtensionInPostFile => raw.replacen(
            "post_profile = \"grbl\"",
            "post_profile_file = \"posts/custom.toml\"",
            1,
        ),
        ProfileRefBoundaryFault::WrongExtensionInMachineFile => {
            format!("machine_file = \"machines/custom.toml\"\n{raw}")
        }
        ProfileRefBoundaryFault::ParentTraversalInFileRef => {
            format!("machine_file = \"../escape/shop.machine.toml\"\n{raw}")
        }
    };
    std::fs::write(&p, content)
        .map_err(|e| StepError::Execution(format!("write fault payload: {e}")))?;

    let st = &mut world.post_state.portable;
    st.temp_guard = Some(TempExtractGuard::new(root.clone()));
    st.work_dir = Some(root);
    st.payload_path = Some(p);
    st.active_boundary_fault = Some(fault);
    Ok(())
}

fn given_missing_external_profile_project(
    world: &mut BddWorld,
    kind: MissingExternalProfileKind,
) -> Result<(), StepError> {
    let root = create_private_temp_extract_dir("bdd_missing_ext_profile")
        .map_err(|e| StepError::Execution(format!("create missing temp dir: {e}")))?;
    let mut proj = make_pure_2d_facing_project("Missing External Profile Job", 50.0, 40.0);
    match kind {
        MissingExternalProfileKind::MachineFile => {
            proj.set_machine_ref(Some(MachineRef::File(
                "machines/nonexistent_shop.machine.toml".to_string(),
            )))
            .map_err(|e| StepError::Execution(format!("set missing machine_file: {e}")))?;
        }
        MissingExternalProfileKind::PostFile => {
            proj.setups[0]
                .set_post_profile_ref(PostProfileRef::File(
                    "posts/nonexistent_shop.post.toml".to_string(),
                ))
                .map_err(|e| StepError::Execution(format!("set missing post_profile_file: {e}")))?;
        }
    }
    let proj_path = root.join("missing_ref.chip.toml");
    proj.save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save missing ref project: {e}")))?;

    let st = &mut world.post_state.portable;
    st.temp_guard = Some(TempExtractGuard::new(root.clone()));
    st.work_dir = Some(root);
    st.project_path = Some(proj_path);
    st.active_missing_kind = Some(kind);
    Ok(())
}

fn given_precedence_dual_profiles(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("prec_suffix", 100, 999);
    let root = create_private_temp_extract_dir("bdd_profile_precedence")
        .map_err(|e| StepError::Execution(format!("create prec temp dir: {e}")))?;
    let cfg_root = root.join("user_cfg");
    let proj_dir = root.join("project_dir");
    std::fs::create_dir_all(cfg_root.join("posts"))
        .map_err(|e| StepError::Execution(format!("create user posts dir: {e}")))?;
    std::fs::create_dir_all(cfg_root.join("machines"))
        .map_err(|e| StepError::Execution(format!("create user machines dir: {e}")))?;
    std::fs::create_dir_all(proj_dir.join("posts"))
        .map_err(|e| StepError::Execution(format!("create proj posts dir: {e}")))?;
    std::fs::create_dir_all(proj_dir.join("machines"))
        .map_err(|e| StepError::Execution(format!("create proj machines dir: {e}")))?;

    let custom_id = format!("shop_shared_post_{suffix}");
    let base_grbl = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl: {e}")))?;

    // User-config version: coord_decimals = 2
    let mut user_custom = clone_post_profile(&base_grbl, &custom_id, "User Config Version")
        .map_err(|e| StepError::Execution(format!("clone user custom: {e}")))?;
    user_custom.coord_decimals = 2;
    save_user_post_profile_in(&user_custom, &cfg_root.join("posts"))
        .map_err(|e| StepError::Execution(format!("save user custom post: {e}")))?;

    // Project-local version: coord_decimals = 5 (must win over user config!)
    let mut proj_custom = clone_post_profile(&base_grbl, &custom_id, "Project Local Version")
        .map_err(|e| StepError::Execution(format!("clone proj custom: {e}")))?;
    proj_custom.coord_decimals = 5;
    export_post_profile_to_path(
        &proj_custom,
        &proj_dir.join(format!("posts/{custom_id}.post.toml")),
    )
    .map_err(|e| StepError::Execution(format!("write proj custom post: {e}")))?;

    // Rogue built-in shadowing attempts in project_dir (must be ignored!)
    let mut rogue_grbl = base_grbl.clone();
    rogue_grbl.is_builtin = false;
    rogue_grbl.coord_decimals = 6;
    export_post_profile_to_path(&rogue_grbl, &proj_dir.join("posts/grbl.post.toml"))
        .map_err(|e| StepError::Execution(format!("write rogue grbl: {e}")))?;

    let mut rogue_mach = resolve_machine_definition("generic", None)
        .map_err(|e| StepError::Execution(format!("resolve generic: {e}")))?;
    rogue_mach.is_builtin = false;
    rogue_mach.travel_mm.x_mm = 9999.0;
    rogue_mach
        .save_to_path(&proj_dir.join("machines/generic.machine.toml"))
        .map_err(|e| StepError::Execution(format!("write rogue generic: {e}")))?;

    let st = &mut world.post_state.portable;
    st.temp_guard = Some(TempExtractGuard::new(root));
    st.config_root = Some(cfg_root);
    st.work_dir = Some(proj_dir);
    st.precedence_custom_post_id = custom_id;
    st.precedence_project_decimals = 5;
    st.precedence_project_name = "Project Local Version".to_string();
    Ok(())
}

fn given_packed_transitive_chipz(world: &mut BddWorld) -> Result<(), StepError> {
    given_portable_project_directory(world)?;
    let proj_path = require_state!(
        world.post_state.portable.project_path.clone(),
        "project_path"
    );
    let work_dir = require_state!(world.post_state.portable.work_dir.clone(), "work_dir");
    let archive_path = work_dir.join("packed_portable.chipz");
    let proj = ProjectDocument::load_from_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("load portable project: {e}")))?;
    export_chipz_bundle(&proj, proj_path.parent(), &[], &[], &archive_path)
        .map_err(|e| StepError::Execution(format!("pack portable chipz: {e}")))?;
    world.post_state.portable.archive_path = Some(archive_path);
    Ok(())
}

fn given_tampered_chipz_zip_slip(world: &mut BddWorld) -> Result<(), StepError> {
    let root = create_private_temp_extract_dir("bdd_tampered_chipz")
        .map_err(|e| StepError::Execution(format!("create tampered temp dir: {e}")))?;
    let archive_path = root.join("tampered_machine_escape.chipz");
    let zip_bytes = crate::builders::geometry::build_stored_zip_bytes(&[(
        "project.chip.toml",
        b"schema_version = 3\nproject_name = \"Tampered\"\nmachine_file = \"../../escape.machine.toml\"\n",
    )]);
    std::fs::write(&archive_path, zip_bytes)
        .map_err(|e| StepError::Execution(format!("write tampered zip: {e}")))?;

    let st = &mut world.post_state.portable;
    st.temp_guard = Some(TempExtractGuard::new(root.clone()));
    st.work_dir = Some(root);
    st.archive_path = Some(archive_path);
    Ok(())
}

// ── When handlers ────────────────────────────────────────────────────────────────────────────────

fn when_inspect_machine_preamble(world: &mut BddWorld) -> Result<(), StepError> {
    let (cfg_root, machine_id) = if let Some((b_id, b_post)) = world
        .post_state
        .builtin_machine
        .as_ref()
        .map(|b| (b.id.clone(), b.default_post_profile.clone()))
    {
        let root = create_private_temp_extract_dir("bdd_inspect_builtin_cfg")
            .map_err(|e| StepError::Execution(format!("create inspect cfg dir: {e}")))?;
        world.post_state.portable.temp_guard = Some(TempExtractGuard::new(root.clone()));
        world.post_state.portable.config_root = Some(root.clone());
        world.post_state.portable.initial_post_id = b_post;
        (root, b_id)
    } else {
        let cfg = require_state!(world.post_state.portable.config_root.clone(), "config_root");
        (cfg, world.post_state.portable.custom_machine_id.clone())
    };
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::InspectMachinePreamble {
            config_root: cfg_root,
            project_dir: None,
            machine_id,
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::MachineInspect(obs) = out else {
        return Err(StepError::Execution(
            "unexpected inspect outcome".to_string(),
        ));
    };
    world.post_state.portable.inspect_obs = Some(obs);
    Ok(())
}

fn when_reset_custom_machine_preamble(world: &mut BddWorld) -> Result<(), StepError> {
    let cfg = require_state!(world.post_state.portable.config_root.clone(), "config_root");
    let mid = world.post_state.portable.custom_machine_id.clone();
    let out =
        world
            .driver
            .portable_profiles_execute(PortableProfilesRequest::SetMachinePreamble {
                config_root: cfg,
                machine_id: mid,
                header: None,
                footer: None,
            })?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::MachineMutation(obs) = out else {
        return Err(StepError::Execution(
            "unexpected mutation outcome".to_string(),
        ));
    };
    world.post_state.portable.inspect_obs = obs.inspect_after.clone();
    world.post_state.portable.mutation_obs = Some(obs);
    Ok(())
}

fn when_attempt_set_builtin_machine_preamble(world: &mut BddWorld) -> Result<(), StepError> {
    let builtin = require_state!(world.post_state.builtin_machine.clone(), "builtin_machine");
    let root = create_private_temp_extract_dir("bdd_builtin_preamble_reject")
        .map_err(|e| StepError::Execution(format!("create reject cfg dir: {e}")))?;
    world.post_state.portable.temp_guard = Some(TempExtractGuard::new(root.clone()));
    world.post_state.portable.config_root = Some(root.clone());
    let out =
        world
            .driver
            .portable_profiles_execute(PortableProfilesRequest::SetMachinePreamble {
                config_root: root,
                machine_id: builtin.id,
                header: Some(vec!["G90 G17".to_string(), "M7".to_string()]),
                footer: Some(vec!["M9".to_string(), "M30".to_string()]),
            })?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::MachineMutation(obs) = out else {
        return Err(StepError::Execution(
            "unexpected mutation outcome".to_string(),
        ));
    };
    world.post_state.portable.mutation_obs = Some(obs);
    Ok(())
}

fn when_switch_custom_machine_post(
    world: &mut BddWorld,
    policy: Option<PreambleDivergencePolicy>,
) -> Result<(), StepError> {
    let cfg = require_state!(world.post_state.portable.config_root.clone(), "config_root");
    let mid = world.post_state.portable.custom_machine_id.clone();
    let target = world.post_state.portable.alternate_post_id.clone();
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::SwitchMachineDefaultPost {
            config_root: cfg,
            machine_id: mid,
            target_post_id: target,
            policy,
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::MachinePostSwitch(obs) = out else {
        return Err(StepError::Execution(
            "unexpected switch outcome".to_string(),
        ));
    };
    world.post_state.portable.inspect_obs = Some(MachinePreambleInspectObs {
        machine_id: world.post_state.portable.custom_machine_id.clone(),
        default_post_profile: obs.resulting_default_post.clone(),
        program_header: obs.effective_header.clone(),
        program_footer: obs.effective_footer.clone(),
        preamble_source: obs.preamble_source,
    });
    world.post_state.portable.switch_obs = Some(obs);
    Ok(())
}

fn when_post_with_explicit_alternate_override(world: &mut BddWorld) -> Result<(), StepError> {
    let cfg = require_state!(world.post_state.portable.config_root.clone(), "config_root");
    let project = require_state!(world.project_doc().cloned(), "project");
    let alt_post = world.post_state.portable.alternate_post_id.clone();
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::PostCustomMachineSetup {
            config_root: cfg,
            project: Box::new(project),
            setup_idx: world.active_setup_idx,
            explicit_override_post_id: Some(alt_post),
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::PortablePost(obs) = out else {
        return Err(StepError::Execution("unexpected post outcome".to_string()));
    };
    world.posted_files = obs.posted_files.clone();
    world.post_state.portable.portable_post_obs = Some(obs);
    Ok(())
}

fn when_load_and_post_portable_project(world: &mut BddWorld) -> Result<(), StepError> {
    let proj_path = require_state!(
        world.post_state.portable.project_path.clone(),
        "project_path"
    );
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::LoadAndPostPortableDir {
            project_path: proj_path,
            setup_idx: 0,
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::PortablePost(obs) = out else {
        return Err(StepError::Execution(
            "unexpected portable post outcome".to_string(),
        ));
    };
    world.posted_files = obs.posted_files.clone();
    world.post_state.portable.portable_post_obs = Some(obs);
    Ok(())
}

fn when_validate_ambiguous_surface(
    world: &mut BddWorld,
    surface: AmbiguousProfileRefSurface,
) -> Result<(), StepError> {
    let work_dir = require_state!(world.post_state.portable.work_dir.clone(), "work_dir");
    let payload_path = world.post_state.portable.payload_path.clone();
    let out =
        world
            .driver
            .portable_profiles_execute(PortableProfilesRequest::ProbeAmbiguousSurface {
                surface,
                work_dir,
                payload_path,
            })?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::RefReject(obs) = out else {
        return Err(StepError::Execution(
            "unexpected reject outcome".to_string(),
        ));
    };
    world.post_state.portable.reject_obs = Some(obs);
    Ok(())
}

fn when_validate_boundary_fault_payload(world: &mut BddWorld) -> Result<(), StepError> {
    let fault = require_state!(
        world.post_state.portable.active_boundary_fault,
        "active_boundary_fault"
    );
    let payload_path = require_state!(
        world.post_state.portable.payload_path.clone(),
        "payload_path"
    );
    let out =
        world
            .driver
            .portable_profiles_execute(PortableProfilesRequest::ProbeBoundaryFault {
                fault,
                payload_path,
            })?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::RefReject(obs) = out else {
        return Err(StepError::Execution("unexpected fault outcome".to_string()));
    };
    world.post_state.portable.reject_obs = Some(obs);
    Ok(())
}

fn when_load_and_resolve_missing_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let kind = require_state!(
        world.post_state.portable.active_missing_kind,
        "active_missing_kind"
    );
    let proj_path = require_state!(
        world.post_state.portable.project_path.clone(),
        "project_path"
    );
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::ProbeMissingExternalProfile {
            kind,
            project_path: proj_path,
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::RefReject(obs) = out else {
        return Err(StepError::Execution(
            "unexpected missing outcome".to_string(),
        ));
    };
    world.post_state.portable.reject_obs = Some(obs);
    Ok(())
}

fn when_resolve_custom_profile_precedence(world: &mut BddWorld) -> Result<(), StepError> {
    let cfg = require_state!(world.post_state.portable.config_root.clone(), "config_root");
    let pdir = require_state!(world.post_state.portable.work_dir.clone(), "project_dir");
    let cid = world.post_state.portable.precedence_custom_post_id.clone();
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::CheckProfilePrecedence {
            config_root: cfg,
            project_dir: pdir,
            custom_post_id: cid,
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::Precedence(obs) = out else {
        return Err(StepError::Execution(
            "unexpected precedence outcome".to_string(),
        ));
    };
    world.post_state.portable.precedence_obs = Some(obs);
    Ok(())
}

fn when_pack_portable_project(world: &mut BddWorld) -> Result<(), StepError> {
    let proj_path = require_state!(
        world.post_state.portable.project_path.clone(),
        "project_path"
    );
    let archive_path = proj_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("portable_packed.chipz");
    let out =
        world
            .driver
            .portable_profiles_execute(PortableProfilesRequest::PackPortableChipz {
                project_path: proj_path,
                archive_path: archive_path.clone(),
            })?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::ChipzPack(obs) = out else {
        return Err(StepError::Execution("unexpected pack outcome".to_string()));
    };
    world.post_state.portable.archive_path = Some(archive_path);
    world.post_state.portable.pack_obs = Some(obs);
    Ok(())
}

fn when_unpack_and_post_chipz(world: &mut BddWorld) -> Result<(), StepError> {
    let archive_path = require_state!(
        world.post_state.portable.archive_path.clone(),
        "archive_path"
    );
    let work_dir = require_state!(world.post_state.portable.work_dir.clone(), "work_dir");
    let extract_dir = work_dir.join("isolated_workstation");
    let out =
        world
            .driver
            .portable_profiles_execute(PortableProfilesRequest::UnpackChipzAndPost {
                archive_path,
                extract_dir,
                setup_idx: 0,
            })?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::ChipzUnpackPost(obs) = out else {
        return Err(StepError::Execution(
            "unexpected unpack post outcome".to_string(),
        ));
    };
    world.posted_files = obs.posted_files.clone();
    world.post_state.portable.unpack_post_obs = Some(obs);
    Ok(())
}

fn when_attempt_unpack_tampered_chipz(world: &mut BddWorld) -> Result<(), StepError> {
    let archive_path = require_state!(
        world.post_state.portable.archive_path.clone(),
        "archive_path"
    );
    let work_dir = require_state!(world.post_state.portable.work_dir.clone(), "work_dir");
    let extract_dir = work_dir.join("tampered_extract");
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::AttemptUnpackTamperedChipz {
            archive_path,
            extract_dir,
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::ChipzUnsafeUnpack(obs) = out else {
        return Err(StepError::Execution(
            "unexpected unsafe unpack outcome".to_string(),
        ));
    };
    world.post_state.portable.unsafe_unpack_obs = Some(obs);
    Ok(())
}

// ── Publicly testable Then verifiers ─────────────────────────────────────────────────────────────

pub fn verify_preamble_matches_post(
    obs: &MachinePreambleInspectObs,
    expected_post: &PostProfile,
) -> Result<(), StepError> {
    ensure_step!(
        obs.program_header == expected_post.program_header,
        "effective preamble {:?} != expected post '{}' header {:?}",
        obs.program_header,
        expected_post.id,
        expected_post.program_header
    );
    ensure_step!(
        obs.program_footer == expected_post.program_footer,
        "effective postamble {:?} != expected post '{}' footer {:?}",
        obs.program_footer,
        expected_post.id,
        expected_post.program_footer
    );
    Ok(())
}

pub fn verify_preamble_source_inherited(obs: &MachinePreambleInspectObs) -> Result<(), StepError> {
    ensure_step!(
        obs.preamble_source == Some(PreambleSource::InheritedFromPost),
        "expected preamble_source InheritedFromPost, got {:?}",
        obs.preamble_source
    );
    Ok(())
}

fn line_matches_template(actual: &str, template: &str) -> bool {
    let a = actual.trim();
    let t = template.trim();
    if a == t {
        return true;
    }
    if t.contains('{') && t.contains('}') {
        let static_tokens: Vec<&str> = t
            .split_whitespace()
            .filter(|tok| !(tok.starts_with('{') && tok.ends_with('}')))
            .collect();
        return !static_tokens.is_empty() && static_tokens.iter().all(|tok| a.contains(tok));
    }
    false
}

pub fn verify_gcode_starts_with_lines(
    files: &[PostOutputFile],
    expected_lines: &[String],
) -> Result<(), StepError> {
    let file = require_step!(files.first(), "no posted G-code files emitted");
    ensure_step!(
        !expected_lines.is_empty(),
        "expected preamble lines must be non-empty"
    );
    for line in expected_lines {
        ensure_step!(
            file.content.lines().any(|l| line_matches_template(l, line)),
            "emitted G-code missing expected preamble line '{line}' in:\n{}",
            file.content
        );
    }
    let first_line_idx = file
        .content
        .lines()
        .position(|l| line_matches_template(l, &expected_lines[0]))
        .unwrap_or(usize::MAX);
    let first_motion_idx = file
        .content
        .lines()
        .position(|l| {
            let t = l.trim();
            t.starts_with("G0 ")
                || t.starts_with("G00 ")
                || t.starts_with("G1 ")
                || t.starts_with("G01 ")
        })
        .unwrap_or(usize::MAX);
    ensure_step!(
        first_line_idx < first_motion_idx,
        "expected preamble line '{}' appeared at line {first_line_idx} after first motion at {first_motion_idx}",
        expected_lines[0]
    );
    Ok(())
}

pub fn verify_gcode_ends_with_lines(
    files: &[PostOutputFile],
    expected_lines: &[String],
) -> Result<(), StepError> {
    let file = require_step!(files.first(), "no posted G-code files emitted");
    ensure_step!(
        !expected_lines.is_empty(),
        "expected postamble lines must be non-empty"
    );
    let non_empty: Vec<&str> = file
        .content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "%")
        .collect();
    ensure_step!(
        non_empty.len() >= expected_lines.len(),
        "emitted G-code shorter than expected postamble ({} < {})",
        non_empty.len(),
        expected_lines.len()
    );
    let tail = &non_empty[non_empty.len() - expected_lines.len()..];
    for (got, want) in tail.iter().zip(expected_lines.iter()) {
        ensure_step!(
            *got == want.trim(),
            "emitted G-code tail {tail:?} does not match expected postamble {expected_lines:?}"
        );
    }
    Ok(())
}

pub fn verify_builtin_update_rejected(obs: &MachinePreambleMutationObs) -> Result<(), StepError> {
    ensure_step!(
        obs.rejected_builtin_read_only,
        "expected built-in machine preamble edit to be rejected as built-in-read-only, got msg='{}'",
        obs.error_message
    );
    Ok(())
}

pub fn verify_switch_updated_default_post(
    obs: &MachinePostSwitchObs,
    expected_post_id: &str,
) -> Result<(), StepError> {
    ensure_step!(
        !obs.confirmation_required,
        "unexpected divergence confirmation requirement: {}",
        obs.error_message
    );
    ensure_step!(
        obs.resulting_default_post
            .eq_ignore_ascii_case(expected_post_id),
        "expected default post '{expected_post_id}', got '{}'",
        obs.resulting_default_post
    );
    Ok(())
}

pub fn verify_switch_requires_confirmation(obs: &MachinePostSwitchObs) -> Result<(), StepError> {
    ensure_step!(
        obs.confirmation_required,
        "expected preamble-postamble-divergence confirmation requirement, got confirmation_required=false msg='{}'",
        obs.error_message
    );
    Ok(())
}

pub fn verify_switch_retained_previous(
    obs: &MachinePostSwitchObs,
    prev_post_id: &str,
    custom_header: &[String],
    custom_footer: &[String],
) -> Result<(), StepError> {
    ensure_step!(
        obs.resulting_default_post
            .eq_ignore_ascii_case(prev_post_id),
        "machine default post changed from '{prev_post_id}' to '{}' despite unconfirmed divergence",
        obs.resulting_default_post
    );
    ensure_step!(
        obs.effective_header == custom_header && obs.effective_footer == custom_footer,
        "custom machine preamble/postamble altered despite unconfirmed divergence"
    );
    Ok(())
}

pub fn verify_switch_policy_outcome(
    obs: &MachinePostSwitchObs,
    policy: PreambleDivergencePolicy,
    custom_header: &[String],
    custom_footer: &[String],
    alternate_post: &PostProfile,
) -> Result<(), StepError> {
    match policy {
        PreambleDivergencePolicy::Keep => {
            ensure_step!(
                obs.effective_header == custom_header && obs.effective_footer == custom_footer,
                "Keep policy failed to retain custom lines: got hdr={:?} ftr={:?}",
                obs.effective_header,
                obs.effective_footer
            );
            ensure_step!(
                obs.preamble_source == Some(PreambleSource::CustomOverride),
                "Keep policy expected CustomOverride source, got {:?}",
                obs.preamble_source
            );
        }
        PreambleDivergencePolicy::Overwrite => {
            ensure_step!(
                obs.effective_header == alternate_post.program_header
                    && obs.effective_footer == alternate_post.program_footer,
                "Overwrite policy failed to adopt alternate post lines: got hdr={:?} ftr={:?}",
                obs.effective_header,
                obs.effective_footer
            );
            ensure_step!(
                obs.preamble_source == Some(PreambleSource::InheritedFromPost),
                "Overwrite policy expected InheritedFromPost source, got {:?}",
                obs.preamble_source
            );
        }
    }
    Ok(())
}

pub fn verify_gcode_omits_custom_lines(
    files: &[PostOutputFile],
    custom_lines: &[String],
) -> Result<(), StepError> {
    let file = require_step!(files.first(), "no posted G-code files emitted");
    let custom_marker = custom_lines
        .iter()
        .find(|l| l.contains("SHOP PREAMBLE") || l.trim() == "M7")
        .ok_or_else(|| StepError::Execution("missing distinct custom marker".to_string()))?;
    ensure_step!(
        !file.content.contains(custom_marker.as_str()),
        "explicit post override erroneously emitted custom machine line '{custom_marker}' in:\n{}",
        file.content
    );
    Ok(())
}

pub fn verify_portable_machine_resolved(
    obs: &PortablePostObs,
    expected_machine_id: &str,
) -> Result<(), StepError> {
    ensure_step!(
        obs.resolved_machine_id
            .eq_ignore_ascii_case(expected_machine_id),
        "expected external machine '{expected_machine_id}', resolved '{}'",
        obs.resolved_machine_id
    );
    Ok(())
}

pub fn verify_portable_dialect_and_preamble(
    files: &[PostOutputFile],
    preamble_token: &str,
    dialect_comment_prefix: &str,
) -> Result<(), StepError> {
    let file = require_step!(files.first(), "no posted G-code files emitted");
    ensure_step!(
        file.content.contains(preamble_token),
        "portable G-code missing custom preamble '{preamble_token}':\n{}",
        file.content
    );
    ensure_step!(
        file.content
            .lines()
            .any(|l| l.trim_start().starts_with(dialect_comment_prefix)),
        "portable G-code missing external post dialect comment prefix '{dialect_comment_prefix}':\n{}",
        file.content
    );
    Ok(())
}

pub fn verify_profile_ref_rejected_with_code(
    obs: &ProfileRefRejectObs,
    expected_code: &str,
) -> Result<(), StepError> {
    ensure_step!(
        obs.rejected,
        "expected rejection '{expected_code}', but operation succeeded"
    );
    ensure_step!(
        obs.error_code == expected_code,
        "expected error code '{expected_code}', got '{}' (message: '{}')",
        obs.error_code,
        obs.error_message
    );
    Ok(())
}

pub fn verify_precedence_project_wins(
    obs: &ProfilePrecedenceObs,
    expected_decimals: usize,
    expected_name: &str,
) -> Result<(), StepError> {
    ensure_step!(
        obs.resolved_custom_coord_decimals == expected_decimals
            && obs.resolved_custom_name == expected_name,
        "expected project-local profile (decimals={expected_decimals}, name='{expected_name}'), got decimals={} name='{}'",
        obs.resolved_custom_coord_decimals,
        obs.resolved_custom_name
    );
    Ok(())
}

pub fn verify_precedence_builtins_unmodified(
    obs: &ProfilePrecedenceObs,
    builtin_grbl_decimals: usize,
    builtin_generic_x_mm: f64,
) -> Result<(), StepError> {
    ensure_step!(
        obs.builtin_grbl_is_builtin && obs.builtin_grbl_coord_decimals == builtin_grbl_decimals,
        "built-in grbl profile was shadowed or modified: is_builtin={} decimals={}",
        obs.builtin_grbl_is_builtin,
        obs.builtin_grbl_coord_decimals
    );
    ensure_step!(
        obs.builtin_machine_is_builtin
            && (obs.builtin_machine_x_travel_mm - builtin_generic_x_mm).abs() < 1e-6,
        "built-in generic machine was shadowed or modified: is_builtin={} x_mm={}",
        obs.builtin_machine_is_builtin,
        obs.builtin_machine_x_travel_mm
    );
    Ok(())
}

pub fn verify_chipz_contains_machine(obs: &ChipzPackObs) -> Result<(), StepError> {
    ensure_step!(
        obs.archive_entries
            .iter()
            .any(|e| e.starts_with("machines/") && e.ends_with(".machine.toml")),
        "chipz archive missing embedded machines/*.machine.toml entry: {:?}",
        obs.archive_entries
    );
    Ok(())
}

pub fn verify_chipz_contains_post(obs: &ChipzPackObs) -> Result<(), StepError> {
    ensure_step!(
        obs.archive_entries
            .iter()
            .any(|e| e.starts_with("posts/") && e.ends_with(".post.toml")),
        "chipz archive missing transitively embedded posts/*.post.toml entry: {:?}",
        obs.archive_entries
    );
    Ok(())
}

pub fn verify_unpacked_resolves_both(
    obs: &ChipzUnpackPostObs,
    expected_machine_id: &str,
    expected_post_id: &str,
) -> Result<(), StepError> {
    ensure_step!(
        obs.unpacked_machine_file
            .as_deref()
            .is_some_and(|p| p.starts_with("machines/") && p.ends_with(".machine.toml")),
        "unpacked project missing embedded machines/*.machine.toml ref: {:?}",
        obs.unpacked_machine_file
    );
    ensure_step!(
        obs.unpacked_post_file
            .as_deref()
            .is_some_and(|p| p.contains("posts/") && p.ends_with(".post.toml")),
        "unpacked machine missing embedded posts/*.post.toml ref: {:?}",
        obs.unpacked_post_file
    );
    ensure_step!(
        obs.resolved_machine_id
            .eq_ignore_ascii_case(expected_machine_id)
            && obs.resolved_post_id.eq_ignore_ascii_case(expected_post_id),
        "unpacked resolved ({}, {}), expected ({expected_machine_id}, {expected_post_id})",
        obs.resolved_machine_id,
        obs.resolved_post_id
    );
    Ok(())
}

pub fn verify_unsafe_entry_path_rejected(obs: &ChipzUnsafeUnpackObs) -> Result<(), StepError> {
    ensure_step!(
        obs.rejected_unsafe_path,
        "expected tampered chipz unpack to be rejected with UnsafeEntryPath, got msg='{}'",
        obs.error_message
    );
    Ok(())
}

// ── Step-bound Then adapters ─────────────────────────────────────────────────────────────────────

fn then_reported_preamble_matches_default_post(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(
        world.post_state.portable.inspect_obs.as_ref(),
        "inspect_obs"
    );
    let post_id = &world.post_state.portable.initial_post_id;
    let post = resolve_post_profile(post_id, None)
        .map_err(|e| StepError::Execution(format!("resolve default post '{post_id}': {e}")))?;
    verify_preamble_matches_post(obs, &post)
}

fn then_preamble_source_is_inherited(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(
        world.post_state.portable.inspect_obs.as_ref(),
        "inspect_obs"
    );
    verify_preamble_source_inherited(obs)
}

fn then_emitted_gcode_starts_with_custom_preamble(world: &mut BddWorld) -> Result<(), StepError> {
    verify_gcode_starts_with_lines(
        &world.posted_files,
        &world.post_state.portable.custom_header,
    )
}

fn then_emitted_gcode_ends_with_custom_postamble(world: &mut BddWorld) -> Result<(), StepError> {
    verify_gcode_ends_with_lines(
        &world.posted_files,
        &world.post_state.portable.custom_footer,
    )
}

fn then_machine_update_rejected_builtin_ro(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(
        world.post_state.portable.mutation_obs.as_ref(),
        "mutation_obs"
    );
    verify_builtin_update_rejected(obs)
}

fn then_default_post_updated_to_alternate(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(world.post_state.portable.switch_obs.as_ref(), "switch_obs");
    verify_switch_updated_default_post(obs, &world.post_state.portable.alternate_post_id)
}

fn then_reported_preamble_matches_alternate_post(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(
        world.post_state.portable.inspect_obs.as_ref(),
        "inspect_obs"
    );
    let alt_id = &world.post_state.portable.alternate_post_id;
    let alt = resolve_post_profile(alt_id, None)
        .map_err(|e| StepError::Execution(format!("resolve alt post '{alt_id}': {e}")))?;
    verify_preamble_matches_post(obs, &alt)
}

fn then_switch_reports_divergence_confirmation(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(world.post_state.portable.switch_obs.as_ref(), "switch_obs");
    verify_switch_requires_confirmation(obs)
}

fn then_switch_retains_previous_post_and_custom_lines(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let obs = require_state!(world.post_state.portable.switch_obs.as_ref(), "switch_obs");
    verify_switch_retained_previous(
        obs,
        &world.post_state.portable.initial_post_id,
        &world.post_state.portable.custom_header,
        &world.post_state.portable.custom_footer,
    )
}

fn then_effective_preamble_matches_policy_outcome(
    world: &mut BddWorld,
    policy: PreambleDivergencePolicy,
) -> Result<(), StepError> {
    let obs = require_state!(world.post_state.portable.switch_obs.as_ref(), "switch_obs");
    let alt_id = &world.post_state.portable.alternate_post_id;
    let alt = resolve_post_profile(alt_id, None)
        .map_err(|e| StepError::Execution(format!("resolve alt post '{alt_id}': {e}")))?;
    verify_switch_policy_outcome(
        obs,
        policy,
        &world.post_state.portable.custom_header,
        &world.post_state.portable.custom_footer,
        &alt,
    )
}

fn then_emitted_gcode_uses_alternate_preamble(world: &mut BddWorld) -> Result<(), StepError> {
    let alt_id = &world.post_state.portable.alternate_post_id;
    let alt = resolve_post_profile(alt_id, None)
        .map_err(|e| StepError::Execution(format!("resolve alt post '{alt_id}': {e}")))?;
    verify_gcode_starts_with_lines(&world.posted_files, &alt.program_header)
}

fn then_emitted_gcode_omits_custom_preamble(world: &mut BddWorld) -> Result<(), StepError> {
    verify_gcode_omits_custom_lines(
        &world.posted_files,
        &world.post_state.portable.custom_header,
    )
}

fn then_loaded_project_resolves_external_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(
        world.post_state.portable.portable_post_obs.as_ref(),
        "portable_post_obs"
    );
    verify_portable_machine_resolved(obs, &world.post_state.portable.expected_portable_machine_id)
}

fn then_emitted_gcode_uses_portable_dialect_and_preamble(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_portable_dialect_and_preamble(
        &world.posted_files,
        &world.post_state.portable.expected_portable_preamble_token,
        &world
            .post_state
            .portable
            .expected_portable_dialect_comment_prefix,
    )
}

fn then_rejected_with_ambiguous_error(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(world.post_state.portable.reject_obs.as_ref(), "reject_obs");
    verify_profile_ref_rejected_with_code(obs, "ambiguous-profile-reference")
}

fn then_rejected_with_boundary_fault(
    world: &mut BddWorld,
    fault: ProfileRefBoundaryFault,
) -> Result<(), StepError> {
    let obs = require_state!(world.post_state.portable.reject_obs.as_ref(), "reject_obs");
    verify_profile_ref_rejected_with_code(obs, fault.as_str())
}

fn then_missing_external_profile_error(
    world: &mut BddWorld,
    _kind: MissingExternalProfileKind,
) -> Result<(), StepError> {
    let obs = require_state!(world.post_state.portable.reject_obs.as_ref(), "reject_obs");
    verify_profile_ref_rejected_with_code(obs, "missing-external-profile-file")
}

fn then_resolved_custom_uses_project_local(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(
        world.post_state.portable.precedence_obs.as_ref(),
        "precedence_obs"
    );
    verify_precedence_project_wins(
        obs,
        world.post_state.portable.precedence_project_decimals,
        &world.post_state.portable.precedence_project_name,
    )
}

fn then_builtins_remain_unmodified(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(
        world.post_state.portable.precedence_obs.as_ref(),
        "precedence_obs"
    );
    let grbl = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve builtin grbl: {e}")))?;
    let generic = resolve_machine_definition("generic", None)
        .map_err(|e| StepError::Execution(format!("resolve builtin generic: {e}")))?;
    verify_precedence_builtins_unmodified(obs, grbl.coord_decimals, generic.travel_mm.x_mm)
}

fn then_chipz_contains_machine_file(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(world.post_state.portable.pack_obs.as_ref(), "pack_obs");
    verify_chipz_contains_machine(obs)
}

fn then_chipz_contains_post_file(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(world.post_state.portable.pack_obs.as_ref(), "pack_obs");
    verify_chipz_contains_post(obs)
}

fn then_unpacked_resolves_both_embedded_files(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(
        world.post_state.portable.unpack_post_obs.as_ref(),
        "unpack_post_obs"
    );
    verify_unpacked_resolves_both(
        obs,
        &world.post_state.portable.expected_portable_machine_id,
        &world.post_state.portable.expected_portable_post_id,
    )
}

fn then_unpacked_gcode_matches_portable_preamble_and_dialect(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_portable_dialect_and_preamble(
        &world.posted_files,
        &world.post_state.portable.expected_portable_preamble_token,
        &world
            .post_state
            .portable
            .expected_portable_dialect_comment_prefix,
    )
}

fn then_unpack_rejected_unsafe_entry_path(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_state!(
        world.post_state.portable.unsafe_unpack_obs.as_ref(),
        "unsafe_unpack_obs"
    );
    verify_unsafe_entry_path_rejected(obs)
}
