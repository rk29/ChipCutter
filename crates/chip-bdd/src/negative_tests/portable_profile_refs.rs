//! Deterministic negative-assertion unit tests for machine preamble overrides,
//! divergence handling, unambiguous portable profile references, precedence, and
//! transitive `.chipz` archive verifiers.

#![allow(clippy::unwrap_used)]

use chip_post::resolve_post_profile;
use chip_project::PreambleSource;

use crate::{
    driver::portable_profiles_types::{
        ChipzPackObs, ChipzUnpackPostObs, ChipzUnsafeUnpackObs, MachinePostSwitchObs,
        MachinePreambleInspectObs, MachinePreambleMutationObs, PortablePostObs,
        ProfilePrecedenceObs, ProfileRefRejectObs,
    },
    negative_tests::{assert_step_param_hygiene, make_post_file},
    steps::{
        params::{
            AmbiguousProfileRefSurface, MissingExternalProfileKind, PreambleDivergencePolicy,
            ProfileRefBoundaryFault,
        },
        post::portable_profiles::{
            verify_builtin_update_rejected, verify_chipz_contains_machine,
            verify_chipz_contains_post, verify_gcode_ends_with_lines,
            verify_gcode_omits_custom_lines, verify_gcode_starts_with_lines,
            verify_portable_dialect_and_preamble, verify_portable_machine_resolved,
            verify_preamble_matches_post, verify_preamble_source_inherited,
            verify_precedence_builtins_unmodified, verify_precedence_project_wins,
            verify_profile_ref_rejected_with_code, verify_switch_policy_outcome,
            verify_switch_requires_confirmation, verify_switch_retained_previous,
            verify_switch_updated_default_post, verify_unpacked_resolves_both,
            verify_unsafe_entry_path_rejected,
        },
    },
};

#[test]
fn portable_profile_step_params_satisfy_kebab_case_and_rejection_hygiene() {
    assert_step_param_hygiene::<PreambleDivergencePolicy>();
    assert_step_param_hygiene::<AmbiguousProfileRefSurface>();
    assert_step_param_hygiene::<ProfileRefBoundaryFault>();
    assert_step_param_hygiene::<MissingExternalProfileKind>();
}

#[test]
fn negative_preamble_inspect_and_gcode_emission_verifiers_reject_mutations() {
    let grbl = resolve_post_profile("grbl", None).unwrap();
    let base_inspect = MachinePreambleInspectObs {
        machine_id: "generic".to_string(),
        default_post_profile: "grbl".to_string(),
        program_header: grbl.program_header.clone(),
        program_footer: grbl.program_footer.clone(),
        preamble_source: Some(PreambleSource::InheritedFromPost),
    };
    assert_rejects_mutations!(
        assertion: base_inspect,
        |o| verify_preamble_matches_post(o, &grbl),
        [
            "altered header" => |o| o.program_header.push("M7".to_string()),
            "altered footer" => |o| o.program_footer.clear(),
        ]
    );
    assert_rejects_mutations!(
        assertion: base_inspect,
        verify_preamble_source_inherited,
        [
            "custom override source" => |o| o.preamble_source = Some(PreambleSource::CustomOverride),
            "missing source" => |o| o.preamble_source = None,
        ]
    );

    let custom_hdr = vec![
        "G90 G17".to_string(),
        "(SHOP PREAMBLE 123)".to_string(),
        "M7".to_string(),
    ];
    let custom_ftr = vec![
        "M9".to_string(),
        "(SHOP POSTAMBLE 123)".to_string(),
        "M30".to_string(),
    ];
    let good_nc = vec![make_post_file(
        "job.nc",
        "G90 G17\n(SHOP PREAMBLE 123)\nM7\nG0 Z5.0\nG1 X10.0 F500\nM9\n(SHOP POSTAMBLE 123)\nM30\n",
    )];
    assert_rejects_mutations!(
        assertion: good_nc,
        |f| verify_gcode_starts_with_lines(f, &custom_hdr),
        [
            "empty files" => |f| f.clear(),
            "missing M7" => |f| f[0].content = f[0].content.replace("M7\n", ""),
            "preamble after motion" => |f| f[0].content = "G0 Z5.0\nG90 G17\n(SHOP PREAMBLE 123)\nM7\n".to_string(),
        ]
    );
    assert_rejects_mutations!(
        assertion: good_nc,
        |f| verify_gcode_ends_with_lines(f, &custom_ftr),
        [
            "empty files" => |f| f.clear(),
            "wrong tail" => |f| f[0].content.push_str("M2\n"),
        ]
    );

    let clean_override_nc = vec![make_post_file("override.nc", "G90 G94 G17\nG0 Z5.0\nM2\n")];
    assert_rejects_mutations!(
        assertion: clean_override_nc,
        |f| verify_gcode_omits_custom_lines(f, &custom_hdr),
        [
            "leaked custom preamble" => |f| f[0].content.push_str("(SHOP PREAMBLE 123)\n"),
        ]
    );
}

#[test]
fn negative_switch_divergence_and_builtin_guard_verifiers_reject_mutations() {
    let linuxcnc = resolve_post_profile("linuxcnc", None).unwrap();
    let custom_hdr = vec!["G90 G17".to_string(), "M7".to_string()];
    let custom_ftr = vec!["M9".to_string(), "M30".to_string()];

    let ro_obs = MachinePreambleMutationObs {
        rejected_builtin_read_only: true,
        error_message: "built-in read-only".to_string(),
        inspect_after: None,
    };
    assert_rejects_mutations!(
        assertion: ro_obs,
        verify_builtin_update_rejected,
        [|o| o.rejected_builtin_read_only = false]
    );

    let div_obs = MachinePostSwitchObs {
        confirmation_required: true,
        error_message: "divergence".to_string(),
        resulting_default_post: "grbl".to_string(),
        effective_header: custom_hdr.clone(),
        effective_footer: custom_ftr.clone(),
        preamble_source: Some(PreambleSource::CustomOverride),
    };
    assert_rejects_mutations!(
        assertion: div_obs,
        verify_switch_requires_confirmation,
        [|o| o.confirmation_required = false]
    );
    assert_rejects_mutations!(
        assertion: div_obs,
        |o| verify_switch_retained_previous(o, "grbl", &custom_hdr, &custom_ftr),
        [
            "changed post" => |o| o.resulting_default_post = "linuxcnc".to_string(),
            "cleared custom header" => |o| o.effective_header.clear(),
        ]
    );

    let keep_obs = MachinePostSwitchObs {
        confirmation_required: false,
        error_message: String::new(),
        resulting_default_post: "linuxcnc".to_string(),
        effective_header: custom_hdr.clone(),
        effective_footer: custom_ftr.clone(),
        preamble_source: Some(PreambleSource::CustomOverride),
    };
    assert_rejects_mutations!(
        assertion: keep_obs,
        |o| verify_switch_updated_default_post(o, "linuxcnc"),
        [
            "confirmation still true" => |o| o.confirmation_required = true,
            "still grbl" => |o| o.resulting_default_post = "grbl".to_string(),
        ]
    );
    assert_rejects_mutations!(
        assertion: keep_obs,
        |o| verify_switch_policy_outcome(o, PreambleDivergencePolicy::Keep, &custom_hdr, &custom_ftr, &linuxcnc),
        [
            "lost custom lines" => |o| o.effective_header = linuxcnc.program_header.clone(),
            "wrong source" => |o| o.preamble_source = Some(PreambleSource::InheritedFromPost),
        ]
    );

    let overwrite_obs = MachinePostSwitchObs {
        confirmation_required: false,
        error_message: String::new(),
        resulting_default_post: "linuxcnc".to_string(),
        effective_header: linuxcnc.program_header.clone(),
        effective_footer: linuxcnc.program_footer.clone(),
        preamble_source: Some(PreambleSource::InheritedFromPost),
    };
    assert_rejects_mutations!(
        assertion: overwrite_obs,
        |o| verify_switch_policy_outcome(o, PreambleDivergencePolicy::Overwrite, &custom_hdr, &custom_ftr, &linuxcnc),
        [
            "retained custom header" => |o| o.effective_header = custom_hdr.clone(),
            "wrong source" => |o| o.preamble_source = Some(PreambleSource::CustomOverride),
        ]
    );
}

#[test]
fn negative_portable_refs_precedence_and_chipz_verifiers_reject_mutations() {
    let post_obs = PortablePostObs {
        resolved_machine_id: "shop-mill-1".to_string(),
        resolved_machine_name: "Shop Mill 1".to_string(),
        posted_files: vec![make_post_file(
            "portable.nc",
            "; PORTABLE CUSTOM PREAMBLE 1\nG90 G17\nM30\n",
        )],
    };
    assert_rejects_mutations!(
        assertion: post_obs,
        |o| verify_portable_machine_resolved(o, "shop-mill-1"),
        [|o| o.resolved_machine_id = "generic".to_string()]
    );
    assert_rejects_mutations!(
        assertion: post_obs.posted_files,
        |f| verify_portable_dialect_and_preamble(f, "; PORTABLE CUSTOM PREAMBLE 1", ";"),
        [
            "missing preamble" => |f| f[0].content = "; comment\nG90\n".to_string(),
            "wrong comment dialect" => |f| f[0].content = "(PORTABLE CUSTOM PREAMBLE 1)\nG90\n".to_string(),
        ]
    );

    let rej_obs = ProfileRefRejectObs {
        rejected: true,
        error_code: "ambiguous-profile-reference".to_string(),
        error_message: "ambiguous".to_string(),
    };
    assert_rejects_mutations!(
        assertion: rej_obs,
        |o| verify_profile_ref_rejected_with_code(o, "ambiguous-profile-reference"),
        [
            "not rejected" => |o| o.rejected = false,
            "wrong code" => |o| o.error_code = "other-error".to_string(),
        ]
    );

    let prec_obs = ProfilePrecedenceObs {
        resolved_custom_coord_decimals: 5,
        resolved_custom_name: "Project Local Version".to_string(),
        builtin_grbl_is_builtin: true,
        builtin_grbl_coord_decimals: 3,
        builtin_machine_is_builtin: true,
        builtin_machine_x_travel_mm: 400.0,
    };
    assert_rejects_mutations!(
        assertion: prec_obs,
        |o| verify_precedence_project_wins(o, 5, "Project Local Version"),
        [
            "user decimals won" => |o| o.resolved_custom_coord_decimals = 2,
            "user name won" => |o| o.resolved_custom_name = "User Config Version".to_string(),
        ]
    );
    assert_rejects_mutations!(
        assertion: prec_obs,
        |o| verify_precedence_builtins_unmodified(o, 3, 400.0),
        [
            "grbl shadowed" => |o| o.builtin_grbl_is_builtin = false,
            "grbl decimals mutated" => |o| o.builtin_grbl_coord_decimals = 6,
            "machine shadowed" => |o| o.builtin_machine_is_builtin = false,
            "machine travel mutated" => |o| o.builtin_machine_x_travel_mm = 9999.0,
        ]
    );

    let pack_obs = ChipzPackObs {
        archive_entries: vec![
            "machines/shop.machine.toml".to_string(),
            "posts/shop.post.toml".to_string(),
            "project.chip.toml".to_string(),
        ],
        custom_machine_files: vec!["machines/shop.machine.toml".to_string()],
        custom_post_files: vec!["posts/shop.post.toml".to_string()],
        custom_tool_files: Vec::new(),
    };
    assert_rejects_mutations!(
        assertion: pack_obs,
        verify_chipz_contains_machine,
        [|o| o.archive_entries.retain(|e| !e.starts_with("machines/"))]
    );
    assert_rejects_mutations!(
        assertion: pack_obs,
        verify_chipz_contains_post,
        [|o| o.archive_entries.retain(|e| !e.starts_with("posts/"))]
    );

    let unpack_obs = ChipzUnpackPostObs {
        unpacked_machine_file: Some("machines/shop.machine.toml".to_string()),
        unpacked_post_file: Some("../posts/shop.post.toml".to_string()),
        resolved_machine_id: "shop-mill".to_string(),
        resolved_post_id: "shop_post".to_string(),
        posted_files: post_obs.posted_files.clone(),
    };
    assert_rejects_mutations!(
        assertion: unpack_obs,
        |o| verify_unpacked_resolves_both(o, "shop-mill", "shop_post"),
        [
            "missing machine ref" => |o| o.unpacked_machine_file = None,
            "missing post ref" => |o| o.unpacked_post_file = None,
            "wrong machine id" => |o| o.resolved_machine_id = "generic".to_string(),
            "wrong post id" => |o| o.resolved_post_id = "grbl".to_string(),
        ]
    );

    let unsafe_obs = ChipzUnsafeUnpackObs {
        rejected_unsafe_path: true,
        error_message: "unsafe entry path".to_string(),
    };
    assert_rejects_mutations!(
        assertion: unsafe_obs,
        verify_unsafe_entry_path_rejected,
        [|o| o.rejected_unsafe_path = false]
    );
}
