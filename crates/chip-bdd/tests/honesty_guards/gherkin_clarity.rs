//! Gherkin behavioral clarity & variable-declaration static guards (per `behavior/RULES.md`).
//!
//! Every allowlist below is partitioned cleanly by Wave 2 domain owner (`p48-m2`–`p48-m5`) and
//! enforces BOTH zero new violations AND zero stale/unused entries so allowlists strictly shrink
//! to `0` by `p48-m6`.

use std::collections::{BTreeMap, BTreeSet};

use chip_bdd::{StepKind, catalog::ALL_SCENARIOS, extract_var_references, parse_var_decl_step};

const VAGUE_THEN_PHRASES: &[&str] = &[
    "cleanly",
    "accurately",
    "properly",
    "reliably",
    "valid results",
    "all pass",
    "with undo",
    "undo-restores",
    "validation-error",
    "with an actionable error",
    "with a clear error",
];

const POS_NEG_THEN_PHRASES: &[&str] = &[
    "while rejecting",
    "and rejects",
    "unless forced while",
    "while protecting",
    "rejects invalid",
];

fn contains_bounded_phrase(haystack_lower: &str, needle: &str) -> bool {
    let bytes = haystack_lower.as_bytes();
    let nlen = needle.len();
    let mut start = 0usize;
    while let Some(rel) = haystack_lower[start..].find(needle) {
        let idx = start + rel;
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let after = idx + nlen;
        let after_ok = after == bytes.len() || !bytes[after].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn is_undo_or_redo_text(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    contains_bounded_phrase(&low, "undo") || contains_bounded_phrase(&low, "redo")
}

fn assert_scenario_allowlist(
    guard_name: &str,
    offending: &BTreeMap<&'static str, String>,
    allowlist: &[(&str, &str)],
) {
    let mut allowed: BTreeMap<&str, &str> = BTreeMap::new();
    let mut duplicate_entries = Vec::new();
    for &(sc_id, owner) in allowlist {
        if allowed.insert(sc_id, owner).is_some() {
            duplicate_entries.push(sc_id.to_string());
        }
    }
    assert!(
        duplicate_entries.is_empty(),
        "Guard `{guard_name}` has duplicate allowlist entries: {duplicate_entries:?}"
    );

    let mut new_violations = Vec::new();
    for (&sc_id, detail) in offending {
        if !allowed.contains_key(sc_id) {
            new_violations.push(format!("{sc_id} — {detail}"));
        }
    }

    let mut stale_entries = Vec::new();
    for &(sc_id, owner) in allowlist {
        if !offending.contains_key(sc_id) {
            stale_entries.push(format!("{sc_id} (owner: {owner})"));
        }
    }

    assert!(
        new_violations.is_empty() && stale_entries.is_empty(),
        "Honesty guard `{guard_name}` failed:\n  NEW violations ({}):\n    - {}\n  STALE allowlist entries to remove ({}):\n    - {}",
        new_violations.len(),
        if new_violations.is_empty() {
            "(none)".to_string()
        } else {
            new_violations.join("\n    - ")
        },
        stale_entries.len(),
        if stale_entries.is_empty() {
            "(none)".to_string()
        } else {
            stale_entries.join("\n    - ")
        },
    );
}

const OSCILLATION_ALLOWLIST: &[(&str, &str)] = &[
    // ── p48-m3 ──
    (
        "setups/stock_modes_and_validation.feature::Configuring fixed stock smaller than the part or with non-positive dimensions fails project validation",
        "p48-m3",
    ),
    (
        "setups/stock_modes_and_validation.feature::Configuring stock carryover to reference the same setup or a later setup fails project validation",
        "p48-m3",
    ),
    // ── p48-m5 ──
    (
        "gui/mcp_multi_agent_connections.feature::Connecting multiple concurrent automation agents updates the bottom status bar from singular to plural active connections",
        "p48-m5",
    ),
    (
        "gui/mcp_multi_agent_connections.feature::Disconnecting connected automation agents decrements the active connection count back to listening",
        "p48-m5",
    ),
];

#[test]
fn no_when_then_oscillation() {
    let mut offending: BTreeMap<&'static str, String> = BTreeMap::new();
    for sc in ALL_SCENARIOS {
        let mut seen_when = false;
        let mut seen_then = false;
        let mut bad_transition: Option<&'static str> = None;
        for step in sc.steps {
            match step.kind {
                StepKind::Given => {
                    if seen_then {
                        bad_transition = Some("Then -> Given");
                    } else if seen_when {
                        bad_transition = Some("When -> Given");
                    }
                }
                StepKind::When => {
                    if seen_then {
                        bad_transition = Some("Then -> When");
                    }
                    seen_when = true;
                }
                StepKind::Then => {
                    seen_then = true;
                }
            }
        }
        if let Some(tr) = bad_transition {
            offending.insert(sc.id, format!("non-monotonic phase transition ({tr})"));
        } else if !seen_when || !seen_then {
            offending.insert(
                sc.id,
                format!("missing required phase (has_when={seen_when}, has_then={seen_then})"),
            );
        }
    }
    assert_scenario_allowlist(
        "no_when_then_oscillation",
        &offending,
        OSCILLATION_ALLOWLIST,
    );
}

const VAGUE_THEN_ALLOWLIST: &[(&str, &str)] = &[
    // ── p48-m2 ──
    (
        "cad/mesh_format_edge_cases.feature::Rejecting 3MF XML files with missing identifiers, invalid numeric attributes, non-UTF-8 payloads, or backslash archive paths cleanly",
        "p48-m2",
    ),
    (
        "cad/mesh_format_edge_cases.feature::Rejecting malformed 3MF containers, transform matrices, and object references cleanly",
        "p48-m2",
    ),
    (
        "cad/mesh_format_edge_cases.feature::Rejecting malformed STL, OBJ, and unsupported mesh format files cleanly",
        "p48-m2",
    ),
    (
        "cad/mesh_format_edge_cases.feature::Rejecting truncated binary STL, unsafe-path 3MF, empty mesh, and invalid OBJ face-index files cleanly",
        "p48-m2",
    ),
    (
        "cad/mesh_formats_and_errors.feature::Rejecting an oversized 3MF archive safely while round-tripping exported binary STL stock meshes with preserved bounds",
        "p48-m2",
    ),
    (
        "cad/mesh_import_and_units.feature::Importing a malformed or path-traversal triangle mesh archive is rejected with a clear error",
        "p48-m2",
    ),
    (
        "cad/model_transform_non_destructive.feature::Applying a non-positive model scale factor is rejected with a clear validation error",
        "p48-m2",
    ),
    (
        "cad/periodic_surfaces_and_entity_measure.feature::Importing periodic conical, toroidal, and filleted parts and reloading a revised STEP model re-matches loop and edge selections cleanly",
        "p48-m2",
    ),
    (
        "cad/step_import_errors.feature::Importing a malformed or geometry-less STEP file fails with a clear load error",
        "p48-m2",
    ),
    (
        "cad/step_import_errors.feature::Importing an empty STEP file fails with a clear load error",
        "p48-m2",
    ),
    (
        "cad/step_surfaces_picking_and_topology.feature::Importing a STEP planar plate with multiple internal through-holes preserves every hole opening and part bounds",
        "p48-m2",
    ),
    (
        "post/post_dialects_and_controls.feature::Post-processing emits cutter compensation, coolant, canned drill cycles with dwell, line numbers, path blending, and vertical-plane arcs while rejecting unsupported extended work offsets",
        "p48-m2",
    ),
    (
        "post/post_dialects_and_controls.feature::Project validation flags operations exceeding 3-axis machine spindle, feedrate, and rotary limits",
        "p48-m2",
    ),
    (
        "post/post_safety_and_profile_guards.feature::G-code posting rejects an empty setup or unsafe injected control characters with a clear error",
        "p48-m2",
    ),
    (
        "project/background_dispatch_cache_and_validation.feature::Background toolpath generation resolves rest-machining waves and multi-setup stock carryover cleanly",
        "p48-m2",
    ),
    (
        "project/background_dispatch_cache_and_validation.feature::Binding explicit box and cylindrical stock and a tool library to standalone backplot persists and resolves accurately",
        "p48-m2",
    ),
    (
        "project/background_dispatch_cache_and_validation.feature::Cancelling an in-flight background toolpath generation stops cleanly without corrupting setup state",
        "p48-m2",
    ),
    (
        "project/background_dispatch_cache_and_validation.feature::Creating a mesh project with an imported fixture model and SVG sketch asset round-trips cleanly through a project bundle",
        "p48-m2",
    ),
    (
        "project/background_dispatch_cache_and_validation.feature::Editing one operation or keep-out regenerates only affected operations while reusing unchanged toolpaths",
        "p48-m2",
    ),
    (
        "project/background_dispatch_cache_and_validation.feature::Exporting all setups in a multi-setup project writes per-setup G-code programs cleanly",
        "p48-m2",
    ),
    (
        "project/background_dispatch_cache_and_validation.feature::Promoting and detaching reusable keep-out regions and updating or removing fixture-plate hardware preserves project integrity",
        "p48-m2",
    ),
    (
        "project/builtin_sample_catalog_coverage.feature::Generating toolpaths for a representative built-in sample project from each machining category produces valid toolpaths for every opened project",
        "p48-m2",
    ),
    (
        "project/persistence_security_and_migration.feature::Rejecting a portable .chipz archive missing its project manifest when unpacking",
        "p48-m2",
    ),
    (
        "project/persistence_security_and_migration.feature::Rejecting a portable .chipz archive with a tampered model checksum when unpacking",
        "p48-m2",
    ),
    (
        "project/persistence_security_and_migration.feature::Rejecting a project referencing an external asset when packing without permission, and allowing explicit opt-in",
        "p48-m2",
    ),
    (
        "project/persistence_security_and_migration.feature::Rejecting a project referencing missing model bytes when packing into a portable bundle",
        "p48-m2",
    ),
    (
        "project/persistence_security_and_migration.feature::Rejecting an oversized portable .chipz archive when unpacking",
        "p48-m2",
    ),
    (
        "project/portable_chipz_bundles.feature::Unpacking a corrupted or path-traversal portable project bundle is rejected with a clear error",
        "p48-m2",
    ),
    (
        "project/project_persistence_and_migration.feature::Opening a corrupted project file or an unsupported future project version fails with a clear error",
        "p48-m2",
    ),
    (
        "project/project_persistence_and_migration.feature::Validating a project warns when a referenced CAD file changed on disk and reports an error when a referenced CAD file is missing",
        "p48-m2",
    ),
    (
        "simulation/backplot_dialects_and_faults.feature::Standalone backplot rejects an oversized external G-code file exceeding the safety size ceiling",
        "p48-m2",
    ),
    (
        "simulation/backplot_dialects_and_faults.feature::Standalone backplot simulates vertical-plane arcs, absolute arc centers, spot and chip-break canned cycles, multi-tool changes, and header stock and tool hints cleanly",
        "p48-m2",
    ),
    (
        "simulation/gcode_arcs_cycles_and_headers.feature::Backplotting radius-mode minor and major circular arcs traces accurate sweep geometry without crashes",
        "p48-m2",
    ),
    (
        "simulation/gpu_heightfield_cutters_and_carryover.feature::Volumetric stock simulation runs cleanly across fast, standard, and fine simulation resolution tiers",
        "p48-m2",
    ),
    (
        "simulation/gpu_parity_and_timeline_scrub.feature::Scrubbing a multi-operation simulation timeline to intermediate and crash timestamps restores checkpoints accurately with monotonic material removal",
        "p48-m2",
    ),
    (
        "simulation/standalone_gcode_backplot.feature::Standalone G-code verification accurately backplots imperial inch, circular arc, canned drilling, and 4th-axis rotary programs without false positives",
        "p48-m2",
    ),
    // ── p48-m3 ──
    (
        "cam/adaptive_3d_roughing.feature::Attempting 3D Adaptive roughing in a pure-2D setup without a 3D model fails with a clear error",
        "p48-m3",
    ),
    (
        "cam/cam_tools_and_cad_edge_coverage.feature::2-linear-plus-rotary axial-parallel machining honors selected STEP face and edge axial boundaries cleanly",
        "p48-m3",
    ),
    (
        "cam/cam_tools_and_cad_edge_coverage.feature::Blind T-slot undercut without an entry bore or exceeding cutter neck reach is rejected cleanly",
        "p48-m3",
    ),
    (
        "cam/cam_tools_and_cad_edge_coverage.feature::Explicit 3D edge deburring traces selected planar-to-cylindrical bore rims and extended open edge chains cleanly",
        "p48-m3",
    ),
    (
        "cam/cam_tools_and_cad_edge_coverage.feature::Fixed-box stock with explicit per-axis alignment and rotated stock placement resolves accurate facing bounds",
        "p48-m3",
    ),
    (
        "cam/cam_tools_and_cad_edge_coverage.feature::Importing a Fusion 360 specialty cutter library converts bull-nose, face-mill, lollipop, slot-mill, dovetail, and engraving cutters accurately",
        "p48-m3",
    ),
    (
        "cam/cam_tools_and_cad_edge_coverage.feature::Multi-part setup combining a positioned STEP solid and a rotated mesh block generates clean toolpaths across both composed parts",
        "p48-m3",
    ),
    (
        "cam/cam_tools_and_cad_edge_coverage.feature::Relative cylindrical stock oriented along the B rotary axis resolves accurate bounds for rotary machining",
        "p48-m3",
    ),
    (
        "cam/cam_tools_and_cad_edge_coverage.feature::Simultaneous 4th-axis full-turn spiral roughing clears rectangular rotary stock corners in multiple radial depths",
        "p48-m3",
    ),
    (
        "cam/drilling_and_helical_boring.feature::Attempting to drill or bore a hole smaller than the assigned cutter diameter fails with a clear error",
        "p48-m3",
    ),
    (
        "cam/extended_presets_finishing_and_advisor.feature::Standard metric T-slot and keyway undercut presets apply standard groove dimensions cleanly",
        "p48-m3",
    ),
    (
        "cam/facing_and_pocket_2d.feature::Attempting to clear a pocket narrower than the assigned cutter diameter fails with a clear error",
        "p48-m3",
    ),
    (
        "cam/facing_and_pocket_2d.feature::Facing respects stock box, model silhouette, and selected region boundaries with the chosen tool containment",
        "p48-m3",
    ),
    (
        "cam/global_tools_and_derived_presets.feature::Switching to a workpiece material without an authored preset flags the mismatch and upgrades to a physics-derived preset while preserving manual overrides",
        "p48-m3",
    ),
    (
        "cam/helical_thread_milling.feature::Configuring a thread mill with a pitch mismatch or insufficient pilot-hole clearance fails with a clear error",
        "p48-m3",
    ),
    (
        "cam/machining_boundaries_25d_and_3d.feature::2D contour clipping to stock bounds trims oversized passes cleanly to the raw stock footprint",
        "p48-m3",
    ),
    (
        "cam/pocket_2d_strategies.feature::Attempting to generate a 2D pocket with an empty selection or an oversized stepover fails with actionable errors",
        "p48-m3",
    ),
    (
        "cam/pocket_2d_strategies.feature::Open 2D pocket on a U-channel 3D model clears open stock margins from free air across all clearing strategies without leaving rim walls",
        "p48-m3",
    ),
    (
        "cam/rotary_4axis_machining.feature::Configuring an inverted rotary angular span fails validation and wrapped geometry intruding into the rotary chuck produces a warning",
        "p48-m3",
    ),
    (
        "cam/rotary_4axis_strategies.feature::Assigning a simultaneous 4th-axis operation to a centerline-locked 2-linear-plus-rotary setup is rejected with a clear error",
        "p48-m3",
    ),
    (
        "cam/rotary_4axis_strategies.feature::Generating wrapped or indexed rotary toolpaths that intrude into the rotary chuck keep-out zone fails with a clear safety error",
        "p48-m3",
    ),
    (
        "cam/tool_and_cutter_validation.feature::Assigning an incompatible cutter type to a machining operation is rejected with a clear error",
        "p48-m3",
    ),
    (
        "cam/tool_and_cutter_validation.feature::Defining a cutter with invalid physical dimensions fails project validation",
        "p48-m3",
    ),
    (
        "cam/tool_library_and_fusion_import.feature::Importing a Fusion 360 tool library converts supported cutters and presets while warning on unsupported tool types",
        "p48-m3",
    ),
    (
        "cam/tool_library_and_fusion_import.feature::Importing a malformed or path-traversal Fusion 360 tool archive is rejected with a clear error",
        "p48-m3",
    ),
    (
        "cam/undercuts_and_3d_deburr.feature::Configuring an undercut or underside deburr operation with an incompatible cutter, mismatched dovetail angle, or insufficient neck clearance is rejected with a clear error",
        "p48-m3",
    ),
    (
        "cam/untested_strategies_and_advisor.feature::3D pencil valley cleanup machines concave fillets left by a larger reference cutter with zero target gouges",
        "p48-m3",
    ),
    (
        "cam/untested_strategies_and_advisor.feature::Wrapped 4-axis rotary toolpath generation wraps a 2D sketch around cylindrical stock with zero rotary collisions",
        "p48-m3",
    ),
    (
        "cam/waterline_3d_machining.feature::3D Waterline slope-angle filtering restricts contours to steep walls and reports an actionable error when the slope band excludes all geometry",
        "p48-m3",
    ),
    (
        "cam/workpiece_material_presets.feature::Changing the project workpiece material auto-matches cutting presets for new and existing operations while preserving manual overrides",
        "p48-m3",
    ),
    (
        "cam/workpiece_material_presets.feature::Selecting a workpiece material matches the closest cutting preset on a tool and falls back within the same material family",
        "p48-m3",
    ),
    (
        "setups/expanded_workholding_fixtures.feature::Low-profile vise reports a validation error when stock width exceeds maximum jaw opening",
        "p48-m3",
    ),
    (
        "setups/expanded_workholding_fixtures.feature::V-block workholding seats cylindrical stock on the V-cradle and guards against rapid collisions",
        "p48-m3",
    ),
    (
        "setups/height_hierarchy_validation.feature::Configuring inverted operation Z height planes fails before toolpath generation",
        "p48-m3",
    ),
    (
        "setups/keepout_and_fixture_avoidance.feature::Excluding the entire cutting area with a keep-out region fails toolpath generation with a clear error",
        "p48-m3",
    ),
    (
        "setups/multi_model_arrangement_and_pose_parity.feature::Reject invalid arrangement spacing or unknown part identifiers with clear error messages",
        "p48-m3",
    ),
    (
        "setups/patterned_model_instancing.feature::Reject invalid pattern counts or negative spacings cleanly without altering existing part placements",
        "p48-m3",
    ),
    (
        "setups/per_setup_orientation_and_stock_placement.feature::Independent per-setup model orientation and placement across two setups with volumetric stock carryover and Undo",
        "p48-m3",
    ),
    (
        "setups/rotary_fixtures_and_plate_clamps.feature::Metric modular fixture plate defaults to staggered combined holes, resolves friendly machine aliases, and balances clamps on opposite ends",
        "p48-m3",
    ),
    (
        "setups/rotary_setup_configuration.feature::Assigning a 4th-axis rotary operation to a standard 3-axis setup is rejected during validation",
        "p48-m3",
    ),
    (
        "setups/sheet_nesting_and_shared_tabs.feature::Reject non-positive sheet dimensions or invalid tool spacing cleanly",
        "p48-m3",
    ),
    (
        "setups/stock_modes_and_validation.feature::Configuring fixed stock smaller than the part or with non-positive dimensions fails project validation",
        "p48-m3",
    ),
    (
        "setups/stock_modes_and_validation.feature::Configuring stock carryover to reference the same setup or a later setup fails project validation",
        "p48-m3",
    ),
    (
        "setups/wcs_orientation_and_origin.feature::Selecting a 3D CAD feature work coordinate system mode on a pure-2D project is rejected with a clear error",
        "p48-m3",
    ),
    (
        "setups/workholding_fixtures_and_keepouts.feature::Configuring a keep-out region with a negative clearance margin fails project validation",
        "p48-m3",
    ),
    (
        "sketches/drawing_group_scaling_and_transform.feature::Reject zero or negative group scale factors cleanly without corrupting existing sketch geometry",
        "p48-m3",
    ),
    (
        "sketches/drawing_group_scaling_and_transform.feature::Scale a multi-shape imported vector drawing containing disjoint contours and circles uniformly around its group center while preserving relative hole-to-outline spacing and regenerating machinable regions",
        "p48-m3",
    ),
    (
        "sketches/dxf_svg_vector_import.feature::Importing a malformed DXF or SVG file fails with a clear parse error",
        "p48-m3",
    ),
    (
        "sketches/hershey_fonts_snapping_and_picking.feature::Rejecting an empty DXF drawing and a malformed SVG vector file reports clear parse errors",
        "p48-m3",
    ),
    (
        "sketches/sketch_primitives_and_vectors.feature::Authoring custom font outline typography supports alignment, rotation, and letter spacing while rejecting corrupt font files cleanly",
        "p48-m3",
    ),
    (
        "sketches/sketch_primitives_and_vectors.feature::Authoring slot, regular-polygon, arc-polyline, and linear hole-grid sketch entities, moving and removing entities, and generating 2D toolpaths succeeds cleanly",
        "p48-m3",
    ),
    // ── p48-m4 ──
    (
        "automation/cli_full_subcommand_parity.feature::Command-line custom fixture attachment, fixture removal, post-processor listing, and built-in sample part generation succeed cleanly",
        "p48-m4",
    ),
    (
        "automation/cli_full_subcommand_parity.feature::Full command-line operation and keep-out management workflow creates, edits, reorders, unsuppresses, and applies keep-outs cleanly",
        "p48-m4",
    ),
    (
        "automation/cli_full_subcommand_parity.feature::Full command-line project and setup management workflow swaps machines, manages models, and maintains setups cleanly",
        "p48-m4",
    ),
    (
        "automation/cli_human_output_and_errors.feature::Adding a custom fixture model and removing workholding fixtures through the command-line persists cleanly",
        "p48-m4",
    ),
    (
        "automation/cli_project_pipeline_and_profiles.feature::Command-line custom post-processor and machine profiles clone, edit, export, import, and protect built-in definitions",
        "p48-m4",
    ),
    (
        "automation/cli_project_pipeline_and_profiles.feature::Command-line project creation, property updates, machine swaps, shared keep-outs, and canonical saves persist accurately",
        "p48-m4",
    ),
    (
        "automation/cli_project_pipeline_and_profiles.feature::Command-line project validation, stock simulation metrology and ray probes, G-code builds, CAD reloads, and portable bundle round-trips succeed",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line operation authoring configures all machining strategies, heights, passes, tabs, rest machining, feed optimization, rotary modes, and selections",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line parametric workholding fixtures, modular fixture plates, and flip and soft-jaw wizards resolve with valid geometry",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line setup rotary kinematics, rigid model poses, per-part placements, and standalone model transforms persist accurately",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line setup stock modes, work coordinate origins, alignments, and stock carryover resolve and persist cleanly",
        "p48-m4",
    ),
    (
        "automation/mcp_and_cli_automation.feature::Local automation server rejects unauthorized or cross-origin requests and preserves Undo history",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation authors and edits parametric sketch shapes including rectangles, circles, slots, polygons, polylines, hole patterns, and engraved text",
        "p48-m4",
    ),
    (
        "automation/mcp_full_surface_and_resources.feature::Automation resource catalog and guided machining prompt templates are discoverable and readable",
        "p48-m4",
    ),
    (
        "automation/mcp_full_surface_and_resources.feature::Core automation tool library, operation, advisor, backplot, bundle, and validation tools succeed cleanly",
        "p48-m4",
    ),
    (
        "automation/mcp_http_sessions_and_errors.feature::Local automation server expires idle client sessions automatically after the inactivity timeout",
        "p48-m4",
    ),
    (
        "automation/mcp_http_sessions_and_errors.feature::Local automation server handles chunked automation messages, health pings, and initialization notifications reliably",
        "p48-m4",
    ),
    // ── p48-m5 ──
    (
        "gui/app_shell_menus_and_picking.feature::External automation controls focus workspace items, toggle viewport display modes, verify G-code backplot, and reject invalid requests",
        "p48-m5",
    ),
    (
        "gui/app_shell_menus_and_picking.feature::Opening top desktop menus, invoking workspace commands, and updating project properties works cleanly",
        "p48-m5",
    ),
    (
        "gui/app_shell_menus_and_picking.feature::Picking faces, edges, loops, holes, sketches, holding tabs, measurements, and transform handles in the 3D viewport updates active targets",
        "p48-m5",
    ),
    (
        "gui/app_shell_menus_and_picking.feature::Switching workspace dock panes, inspector modes, machinability diagnostics, and backplot views renders cleanly",
        "p48-m5",
    ),
    (
        "gui/browser_controls_and_menus.feature::Project Browser context menu actions apply or suppress keep-out regions, duplicate setups and fixtures, and sync tools from the machine library with Undo",
        "p48-m5",
    ),
    (
        "gui/browser_controls_and_menus.feature::Renaming an item inline in the Project Browser commits on Enter, cancels on Escape, and supports atomic Undo",
        "p48-m5",
    ),
    (
        "gui/desktop_camera_navigation_and_panels.feature::Inspecting standalone backplot diagnostics highlights the offending line in the G-code preview",
        "p48-m5",
    ),
    (
        "gui/desktop_camera_navigation_and_panels.feature::Navigating the Project Browser tree with keyboard arrows, expand, collapse, rename, and delete shortcuts updates focus safely",
        "p48-m5",
    ),
    (
        "gui/desktop_camera_navigation_and_panels.feature::Orbiting, panning, and zooming the 3D viewport honors every supported mouse navigation preset",
        "p48-m5",
    ),
    (
        "gui/desktop_camera_navigation_and_panels.feature::Running actions from the Command Palette and browsing Post-Processor profile tabs execute cleanly with stable layout",
        "p48-m5",
    ),
    (
        "gui/desktop_camera_navigation_and_panels.feature::Switching standard camera views and toggling perspective and orthographic projection updates the 3D viewport orientation",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Application Settings MCP server setup, Project Properties custom materials, and Post Profile Inspector tabs edit safely",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Command Palette commands, bottom status bar controls, and Diagnostics Log severity filters operate across the full workspace",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Live GUI automation bridge focuses every workspace entity kind and runs background export and simulation jobs cleanly",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Offscreen 3D viewport renders rotary sector previews, GPU heightfield and cylindrical stock, specialty cutter meshes, and measurement HUD cards",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Operation Inspector renders indexed 3+1, undercut, dovetail, 3D deburr, and feed-optimization cards cleanly",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Project Browser models and tools sections render multi-body assemblies, fixture and transform badges, and tool catalogs cleanly",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Standalone G-Code Backplot Inspector stock modes and G-Code Preview controls operate accurately",
        "p48-m5",
    ),
    (
        "gui/drawing_group_scaling_ui.feature::Scale and center a multi-shape vector drawing inside the 2D import dialog and verify the preview dimensions update before committing",
        "p48-m5",
    ),
    (
        "gui/drawing_group_scaling_ui.feature::Scale, move, and rotate an imported multi-shape sketch layer from the Sketch Inspector group transform controls and revert cleanly with undo",
        "p48-m5",
    ),
    (
        "gui/gui_mcp_bridge_workflows.feature::An external automation agent creates and edits setups, operations, fixtures, and keep-out regions on the live workspace with Undo and Redo",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Authoring and editing 2D sketch entities with snapping and construction geometry toggles works cleanly in the Sketch Inspector",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Editing 2.5D and specialty strategy pass tabs in the Operation Inspector invalidates toolpaths and reverts cleanly on Undo",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Editing 3D surface and 4-axis rotary pass tabs in the Operation Inspector updates parameters and reverts cleanly on Undo",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Machine Manager and Post-Processor dialogs keep built-in profiles read-only while supporting cloning, editing, and deleting custom profiles",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Managing cutters, geometry, material cutting presets, and tool library import inside the Tool Library dialog persists changes with Undo",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Navigating Setup Inspector stock, heights, fixtures, fixture-plate grid, rotary, and part-placement tabs updates setup configuration cleanly",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Settings dialog toggles theme, display units, preferences, and automation controls while Project Properties edits project metadata",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Workholding wizard dialogs and Mesh and Vector import dialogs complete configuration workflows cleanly",
        "p48-m5",
    ),
    (
        "gui/machine_switch_tool_swap.feature::Switching the target CNC machine proposes compatible tool replacements and applies the swap atomically",
        "p48-m5",
    ),
    (
        "gui/nesting_patterns_and_shared_tabs_ui.feature::Create rectangular, polar, and mirrored part instances from the Setup Inspector pattern controls and revert with undo",
        "p48-m5",
    ),
    (
        "gui/operation_inspector_tabs_and_passes.feature::Configuring 2.5D milling, drilling, threading, chamfer, engraving, and undercut passes in the Operation Inspector Passes tab updates strategy parameters cleanly",
        "p48-m5",
    ),
    (
        "gui/operation_inspector_tabs_and_passes.feature::Configuring 3D surfacing, 3D deburring, 4th-axis rotary passes, Z-heights, and linking in the Operation Inspector updates operation settings cleanly",
        "p48-m5",
    ),
    (
        "gui/operation_inspector_tabs_and_passes.feature::Configuring cutting area boundaries, rotary axial windows, and keep-out regions in the Operation Inspector Geometry tab updates boundary settings cleanly",
        "p48-m5",
    ),
    (
        "gui/operation_inspector_tabs_and_passes.feature::Selecting cutters, switching material presets, and editing coupled speeds and feeds in the Operation Inspector Tool tab updates cutting parameters cleanly",
        "p48-m5",
    ),
    (
        "gui/project_session_and_measurement.feature::Measuring the vertical distance between two planar faces in the 3D viewport lets the machinist apply the measured depth to an operation's bottom height with Undo",
        "p48-m5",
    ),
    (
        "gui/project_session_and_measurement.feature::Recovering a project whose referenced CAD file is missing rebinds existing operations when a replacement model is loaded",
        "p48-m5",
    ),
    (
        "gui/settings_machine_gcode_and_simulation_ui.feature::Browsing, cloning, customizing, applying, and deleting a custom machine profile in Machine Manager works cleanly",
        "p48-m5",
    ),
    (
        "gui/settings_machine_gcode_and_simulation_ui.feature::Driving playback controls, scrubbing modes, tolerances, and metrology cards in the Simulation panel updates timeline state",
        "p48-m5",
    ),
    (
        "gui/settings_machine_gcode_and_simulation_ui.feature::Switching the simulation stock display to cutting-speed renders the peripheral speed heatmap and legend cleanly",
        "p48-m5",
    ),
    (
        "gui/settings_machine_gcode_and_simulation_ui.feature::Switching the simulation stock display to error-deviation renders the deviation heatmap and legend cleanly",
        "p48-m5",
    ),
    (
        "gui/settings_machine_gcode_and_simulation_ui.feature::Switching the simulation stock display to surface-finish renders the surface finish heatmap and legend cleanly",
        "p48-m5",
    ),
    (
        "gui/setup_inspector_tabs_and_fixtures.feature::Adding, configuring, duplicating, and removing standard and catalog workholding fixtures in the Setup Inspector manages fixture geometry cleanly",
        "p48-m5",
    ),
    (
        "gui/setup_inspector_tabs_and_fixtures.feature::Configuring WCS orientation, origin anchors, target bodies, and probed-pin datum in the Setup Inspector updates work coordinates cleanly",
        "p48-m5",
    ),
    (
        "gui/setup_inspector_tabs_and_fixtures.feature::Configuring a modular fixture plate, dowel pins, and bolt-down clamps in the Setup Inspector validates and snaps grid hardware cleanly",
        "p48-m5",
    ),
    (
        "gui/setup_inspector_tabs_and_fixtures.feature::Managing multi-part inclusion, XY arrangement, and per-part placement in the Setup Inspector updates setup parts independently",
        "p48-m5",
    ),
    (
        "gui/setup_inspector_tabs_and_fixtures.feature::Switching raw stock modes, alignment options, and stock carryover in the Setup Inspector updates stock configuration cleanly",
        "p48-m5",
    ),
    (
        "gui/tool_library_and_browser_context_menus.feature::Creating, switching cutter profiles, and inspecting 2D schematics for every cutter shape in the Tool Library updates cutter geometry cleanly",
        "p48-m5",
    ),
    (
        "gui/tool_library_and_browser_context_menus.feature::Filtering tools, cloning built-in cutters, managing derived material presets, and guarding in-use tool deletion in the Tool Library works cleanly",
        "p48-m5",
    ),
    (
        "gui/tool_library_and_browser_context_menus.feature::Invoking Project Browser context menus on Project, Models, Sketches, Sketch Entities, Keep-Out Regions, and Tools performs each action cleanly",
        "p48-m5",
    ),
    (
        "gui/tool_library_and_browser_context_menus.feature::Invoking Project Browser context menus on Setups, Operations, and Fixtures adds, suppresses, reorders, duplicates, and deletes items cleanly",
        "p48-m5",
    ),
    (
        "gui/viewport_capture_and_gizmo_rendering.feature::Capturing a 3D viewport snapshot displays generated toolpaths, the cutter assembly, and simulated stock",
        "p48-m5",
    ),
    (
        "gui/viewport_capture_and_gizmo_rendering.feature::Capturing a 3D viewport snapshot displays machining boundaries, keep-out regions, reach warnings, and measurement callouts",
        "p48-m5",
    ),
    (
        "gui/viewport_capture_and_gizmo_rendering.feature::Capturing a 3D viewport snapshot displays part transform, stock origin, rotary axis, and active 2D sketch visual guides",
        "p48-m5",
    ),
    (
        "gui/viewport_transform_gizmo_and_placement.feature::Activate the 3D transform gadget on a single-part setup using the keyboard shortcut or inspector toggle and dismiss it with Escape",
        "p48-m5",
    ),
    (
        "gui/workholding_wizards_and_sketch_editor.feature::Editing 2D sketch primitives, typography modes, layers, construction flags, and quick operations updates regions cleanly",
        "p48-m5",
    ),
    (
        "gui/workspace_polish_and_status_bar.feature::Clicking the bottom status bar automation control toggles the local automation server cleanly while keeping status bar layout stable",
        "p48-m5",
    ),
    (
        "gui/workspace_shortcuts_and_gizmos.feature::Backplot Inspector overrides tool and stock settings, re-verifies external G-code, and exits Backplot Mode without mutating the open project",
        "p48-m5",
    ),
    (
        "gui/workspace_shortcuts_and_gizmos.feature::Command Palette, global keyboard shortcuts, menus, toolbar, Shortcuts Cheatsheet, About dialog, and Escape cancellation cascade respond reliably",
        "p48-m5",
    ),
    (
        "gui/workspace_shortcuts_and_gizmos.feature::Dragging a placed part with the 3D translate and rotate transform gizmo supports snap, snap-bypass, single atomic Undo, and Keep-Out Inspector clearance edits",
        "p48-m5",
    ),
    (
        "gui/workspace_shortcuts_and_gizmos.feature::Simulation Timeline playback and metrology, CAM G-Code Preview, and Diagnostics Log filtering and clearing operate smoothly in workspace panes",
        "p48-m5",
    ),
    (
        "gui/workspace_shortcuts_and_gizmos.feature::Viewport overlays support picking stock corners on the 27-point origin overlay, orienting via ViewCube, inspecting the reach legend, and placing manual holding tabs interactively",
        "p48-m5",
    ),
    (
        "gui/workspace_shortcuts_and_gizmos.feature::Welcome screen opens a built-in sample project into the first workspace tab, tracks recent projects, and fits the 3D viewport camera",
        "p48-m5",
    ),
];

#[test]
fn no_vague_then_phrasing() {
    let mut offending: BTreeMap<&'static str, String> = BTreeMap::new();
    for sc in ALL_SCENARIOS {
        let mut hits = Vec::new();
        for step in sc.steps {
            if step.kind != StepKind::Then {
                continue;
            }
            let low = step.text.to_ascii_lowercase();
            for &phrase in VAGUE_THEN_PHRASES {
                if contains_bounded_phrase(&low, phrase) {
                    hits.push(format!("`{phrase}` in `Then {}`", step.text));
                    break;
                }
            }
        }
        if !hits.is_empty() {
            offending.insert(sc.id, hits.join("; "));
        }
    }
    assert_scenario_allowlist("no_vague_then_phrasing", &offending, VAGUE_THEN_ALLOWLIST);
}

const POS_NEG_BUNDLING_ALLOWLIST: &[(&str, &str)] = &[
    // ── p48-m4 ──
    (
        "automation/cli_full_subcommand_parity.feature::Full command-line tool library management workflow edits, duplicates, prunes, syncs tools, manages cutting presets, and refuses removing an in-use tool without force",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line operation authoring configures all machining strategies, heights, passes, tabs, rest machining, feed optimization, rotary modes, and selections",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line setup rotary kinematics, rigid model poses, per-part placements, and standalone model transforms persist accurately",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line setup stock modes, work coordinate origins, alignments, and stock carryover resolve and persist cleanly",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation configures 4th-axis rotary setup parameters, stock shapes, work coordinate datums, and part poses accurately",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation manages specialty tool library cutters, machine profiles, and post-processor profiles with export and import",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation places standard workholding fixtures with geometric telemetry and rejects invalid fixture dimensions",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation verifies multi-tool external G-code across box and cylindrical stock definitions and exports the machined stock mesh",
        "p48-m4",
    ),
];

#[test]
fn no_positive_negative_bundling() {
    let mut offending: BTreeMap<&'static str, String> = BTreeMap::new();
    for sc in ALL_SCENARIOS {
        let mut hits = Vec::new();
        for step in sc.steps {
            if step.kind != StepKind::Then {
                continue;
            }
            let low = step.text.to_ascii_lowercase();
            for &phrase in POS_NEG_THEN_PHRASES {
                if contains_bounded_phrase(&low, phrase) {
                    hits.push(format!("`{phrase}` in `Then {}`", step.text));
                    break;
                }
            }
        }
        if !hits.is_empty() {
            offending.insert(sc.id, hits.join("; "));
        }
    }
    assert_scenario_allowlist(
        "no_positive_negative_bundling",
        &offending,
        POS_NEG_BUNDLING_ALLOWLIST,
    );
}

const SIDE_EFFECT_UNDO_ALLOWLIST: &[(&str, &str)] = &[
    // ── p48-m3 ──
    (
        "cam/global_tools_and_derived_presets.feature::Switching to a workpiece material without an authored preset flags the mismatch and upgrades to a physics-derived preset while preserving manual overrides",
        "p48-m3",
    ),
    (
        "cam/workpiece_material_presets.feature::Changing the project workpiece material auto-matches cutting presets for new and existing operations while preserving manual overrides",
        "p48-m3",
    ),
    (
        "setups/per_setup_orientation_and_stock_placement.feature::Independent per-setup model orientation and placement across two setups with volumetric stock carryover and Undo",
        "p48-m3",
    ),
    // ── p48-m4 ──
    (
        "automation/mcp_and_cli_automation.feature::Local automation server rejects unauthorized or cross-origin requests and preserves Undo history",
        "p48-m4",
    ),
    // ── p48-m5 ──
    (
        "gui/browser_controls_and_menus.feature::Project Browser context menu actions apply or suppress keep-out regions, duplicate setups and fixtures, and sync tools from the machine library with Undo",
        "p48-m5",
    ),
    (
        "gui/browser_controls_and_menus.feature::Renaming an item inline in the Project Browser commits on Enter, cancels on Escape, and supports atomic Undo",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Viewport face-pick Lay Flat and edge-pick Align Edge orient single-part and multi-part setups accurately",
        "p48-m5",
    ),
    (
        "gui/drawing_group_scaling_ui.feature::Scale, move, and rotate an imported multi-shape sketch layer from the Sketch Inspector group transform controls and revert cleanly with undo",
        "p48-m5",
    ),
    (
        "gui/gui_mcp_bridge_workflows.feature::An external automation agent creates and edits setups, operations, fixtures, and keep-out regions on the live workspace with Undo and Redo",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Editing 2.5D and specialty strategy pass tabs in the Operation Inspector invalidates toolpaths and reverts cleanly on Undo",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Editing 3D surface and 4-axis rotary pass tabs in the Operation Inspector updates parameters and reverts cleanly on Undo",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Managing cutters, geometry, material cutting presets, and tool library import inside the Tool Library dialog persists changes with Undo",
        "p48-m5",
    ),
    (
        "gui/machine_switch_tool_swap.feature::Switching the target CNC machine proposes compatible tool replacements and applies the swap atomically",
        "p48-m5",
    ),
    (
        "gui/nesting_patterns_and_shared_tabs_ui.feature::Create rectangular, polar, and mirrored part instances from the Setup Inspector pattern controls and revert with undo",
        "p48-m5",
    ),
    (
        "gui/project_session_and_measurement.feature::Measuring the vertical distance between two planar faces in the 3D viewport lets the machinist apply the measured depth to an operation's bottom height with Undo",
        "p48-m5",
    ),
    (
        "gui/tabbed_multi_project_workspace.feature::Opening multiple projects creates separate workspace tabs and switching between them isolates active selection, undo history, and 3D viewport geometry",
        "p48-m5",
    ),
    (
        "gui/tool_library_and_browser_context_menus.feature::Invoking Project Browser context menus on Setups, Operations, and Fixtures adds, suppresses, reorders, duplicates, and deletes items cleanly",
        "p48-m5",
    ),
    (
        "gui/undo_redo_document_history.feature::Undoing and redoing document edits restores prior project states and clears redo history after a new edit",
        "p48-m5",
    ),
    (
        "gui/viewport_transform_gizmo_and_placement.feature::Drag axial and planar handles on the 3D transform gadget with snapping enabled and revert the entire drag with a single undo step",
        "p48-m5",
    ),
    (
        "gui/workspace_shortcuts_and_gizmos.feature::Dragging a placed part with the 3D translate and rotate transform gizmo supports snap, snap-bypass, single atomic Undo, and Keep-Out Inspector clearance edits",
        "p48-m5",
    ),
];

#[test]
fn no_side_effect_undo_bundling() {
    let mut offending: BTreeMap<&'static str, String> = BTreeMap::new();
    for sc in ALL_SCENARIOS {
        let given_steps: Vec<&str> = sc
            .steps
            .iter()
            .filter(|s| s.kind == StepKind::Given)
            .map(|s| s.text)
            .collect();
        let when_steps: Vec<&str> = sc
            .steps
            .iter()
            .filter(|s| s.kind == StepKind::When)
            .map(|s| s.text)
            .collect();
        let then_steps: Vec<&str> = sc
            .steps
            .iter()
            .filter(|s| s.kind == StepKind::Then)
            .map(|s| s.text)
            .collect();

        let when_has_undo = when_steps.iter().any(|t| is_undo_or_redo_text(t));
        let then_has_undo = then_steps.iter().any(|t| is_undo_or_redo_text(t));
        if !when_has_undo && !then_has_undo {
            continue;
        }

        let all_when_undo = !when_steps.is_empty()
            && when_steps.iter().all(|t| is_undo_or_redo_text(t))
            && when_steps.len() <= 2;
        let given_has_undo = given_steps.iter().any(|t| is_undo_or_redo_text(t));
        let all_then_undo =
            !then_steps.is_empty() && then_steps.iter().all(|t| is_undo_or_redo_text(t));
        let is_clean_redo_clear =
            !when_has_undo && when_steps.len() == 1 && given_has_undo && all_then_undo;

        if !all_when_undo && !is_clean_redo_clear {
            offending.insert(
                sc.id,
                format!(
                    "undo/redo bundled outside a standalone Undo/Redo scenario (when_count={}, when_has_undo={when_has_undo}, then_has_undo={then_has_undo})",
                    when_steps.len()
                ),
            );
        }
    }
    assert_scenario_allowlist(
        "no_side_effect_undo_bundling",
        &offending,
        SIDE_EFFECT_UNDO_ALLOWLIST,
    );
}

const WHEN_COMPLEXITY_ALLOWLIST: &[(&str, &str)] = &[
    // ── p48-m2 ──
    (
        "cad/mesh_formats_and_errors.feature::Importing 3MF models with native unit declarations, multi-object transform assemblies, and OBJ polygon meshes preserves accurate part dimensions",
        "p48-m2",
    ),
    (
        "cad/mesh_formats_and_errors.feature::Rejecting an oversized 3MF archive safely while round-tripping exported binary STL stock meshes with preserved bounds",
        "p48-m2",
    ),
    (
        "cad/periodic_surfaces_and_entity_measure.feature::Importing periodic conical, toroidal, and filleted parts and reloading a revised STEP model re-matches loop and edge selections cleanly",
        "p48-m2",
    ),
    (
        "cad/step_surfaces_picking_and_topology.feature::Expanding a 3D selection collects connected open edge chains, coplanar faces, matching-diameter holes, and coaxial bores",
        "p48-m2",
    ),
    (
        "cad/step_surfaces_picking_and_topology.feature::Filtering 3D part picking selects faces, edges, edge loops, and cylindrical holes with accurate outward face normals",
        "p48-m2",
    ),
    (
        "post/post_dialects_and_controls.feature::Post-processing emits cutter compensation, coolant, canned drill cycles with dwell, line numbers, path blending, and vertical-plane arcs while rejecting unsupported extended work offsets",
        "p48-m2",
    ),
    (
        "post/post_safety_and_profile_guards.feature::Built-in post-processor profiles reject direct modification or deletion while cloning to a custom profile succeeds",
        "p48-m2",
    ),
    (
        "project/background_dispatch_cache_and_validation.feature::Editing one operation or keep-out regenerates only affected operations while reusing unchanged toolpaths",
        "p48-m2",
    ),
    (
        "project/builtin_sample_catalog_coverage.feature::Generating toolpaths for a representative built-in sample project from each machining category produces valid toolpaths for every opened project",
        "p48-m2",
    ),
    (
        "project/builtin_sample_catalog_coverage.feature::Opening all built-in sample projects across 2D milling, 3D surfacing, 4-axis rotary, V-carve inlay, and workholding categories validates with zero errors",
        "p48-m2",
    ),
    (
        "project/builtin_sample_persistence.feature::Saving a built-in sample project with synthetic part and fixture geometry as a standalone project file reloads cleanly",
        "p48-m2",
    ),
    (
        "project/builtin_sample_zero_warnings.feature::Opening built-in sample projects across the catalog reports zero validation warnings, zero preset material mismatches, and zero unintended machinability warnings",
        "p48-m2",
    ),
    (
        "simulation/crash_and_gouge_detection.feature::Striking a vise or clamp reports a critical fixture collision while shallow cutting within a spoilboard's allowed overcut does not",
        "p48-m2",
    ),
    (
        "simulation/gpu_heightfield_cutters_and_carryover.feature::GPU-accelerated top-down 2.5D stock simulation matches standard top-down material removal within tolerance",
        "p48-m2",
    ),
    (
        "simulation/gpu_heightfield_cutters_and_carryover.feature::GPU-accelerated volumetric stock simulation and metrology match standard simulation across shaped cutters",
        "p48-m2",
    ),
    (
        "simulation/gpu_heightfield_cutters_and_carryover.feature::Volumetric stock simulation runs cleanly across fast, standard, and fine simulation resolution tiers",
        "p48-m2",
    ),
    (
        "simulation/gpu_parity_and_timeline_scrub.feature::GPU-accelerated volumetric and 4th-axis rotary stock simulation matches standard remaining-stock metrology and collision diagnostics within tolerance",
        "p48-m2",
    ),
    (
        "simulation/gpu_parity_and_timeline_scrub.feature::Scrubbing a multi-operation simulation timeline to intermediate and crash timestamps restores checkpoints accurately with monotonic material removal",
        "p48-m2",
    ),
    (
        "simulation/gpu_parity_and_timeline_scrub.feature::Wide-shank rubbing collisions are detected explicitly and top-down stock simulation warns when an undercut part requires full 3D volumetric simulation",
        "p48-m2",
    ),
    (
        "simulation/surface_speed_and_finish_heatmap.feature::Ball-nose finishing pass flags low-speed center-tip rubbing zones with quantitative surface speed and finish metrics",
        "p48-m2",
    ),
    (
        "simulation/surface_speed_and_finish_heatmap.feature::Enabling surface cutting-speed and finish analysis leaves remaining-stock metrology and collision diagnostics unchanged",
        "p48-m2",
    ),
    (
        "simulation/surface_speed_and_finish_heatmap.feature::Simultaneous 4th-axis rotary machining evaluates combined linear and rotary surface velocity for spikes and dwell zones",
        "p48-m2",
    ),
    (
        "simulation/volumetric_and_rotary_simulation.feature::4th-axis rotary stock simulation removes material across rotary moves and detects rotary chuck collisions",
        "p48-m2",
    ),
    // ── p48-m3 ──
    (
        "cam/global_tools_and_derived_presets.feature::Cutters from the global tool library remain available across machine switches while prioritizing the active machine's preferred tools",
        "p48-m3",
    ),
    (
        "cam/global_tools_and_derived_presets.feature::Switching to a workpiece material without an authored preset flags the mismatch and upgrades to a physics-derived preset while preserving manual overrides",
        "p48-m3",
    ),
    (
        "cam/operation_lifecycle_and_advisor.feature::Engagement-aware feedrate optimization slows cutting moves into concave arcs and sharp corners without altering rapids, plunges, or canned drill cycles",
        "p48-m3",
    ),
    (
        "cam/operation_lifecycle_and_advisor.feature::Suppressing an operation excludes it from generation and posting, while editing an upstream roughing operation flags downstream rest operations out of date",
        "p48-m3",
    ),
    (
        "cam/operation_lifecycle_and_advisor.feature::The Machinability Advisor flags critical cutting hazards against workpiece material and machine limits, and applying its recommended fix resolves the hazard",
        "p48-m3",
    ),
    (
        "cam/reach_and_machinability_advisor.feature::The Machinability Advisor flags spindle-power stall on a lower-power machine that passes on a higher-power mill and clears deflection hazards once cut depth is reduced",
        "p48-m3",
    ),
    (
        "cam/rotary_box_stock_and_eccentric_machining.feature::Rotary Machinability Advisor evaluates radial depth and preceding roughing allowance while rotary cycle-time estimates match simulation",
        "p48-m3",
    ),
    (
        "cam/tool_library_and_fusion_import.feature::Coupled feeds-and-speeds calculations update spindle speed, feedrate, chipload, and radial chip thinning accurately",
        "p48-m3",
    ),
    (
        "cam/undercut_and_thread_verification.feature::Simulating a thread mill plunging into solid stock or exceeding neck reach reports critical diagnostics",
        "p48-m3",
    ),
    (
        "cam/workpiece_material_presets.feature::Changing the project workpiece material auto-matches cutting presets for new and existing operations while preserving manual overrides",
        "p48-m3",
    ),
    (
        "setups/expanded_workholding_fixtures.feature::1-2-3 setup blocks support stock in any of the three face-up orientations with collision guarding and project persistence",
        "p48-m3",
    ),
    (
        "setups/expanded_workholding_fixtures.feature::Low-profile vise preset clamps stock within its jaw capacity with reversible step jaws and guards against rapid collisions",
        "p48-m3",
    ),
    (
        "setups/expanded_workholding_fixtures.feature::Matched machinist parallels elevate stock for through-cuts while guarding against cutter collisions into the parallels",
        "p48-m3",
    ),
    (
        "setups/expanded_workholding_fixtures.feature::V-block workholding seats cylindrical stock on the V-cradle and guards against rapid collisions",
        "p48-m3",
    ),
    (
        "setups/height_hierarchy_validation.feature::Configuring inverted operation Z height planes fails before toolpath generation",
        "p48-m3",
    ),
    (
        "setups/keepout_and_fixture_avoidance.feature::Automatic rapid fixture avoidance lifts rapid moves safely over intermediate clamps to prevent fixture collisions",
        "p48-m3",
    ),
    (
        "setups/modular_fixture_plates.feature::Modular fixture plate grid snapping, slot validation, and collision protection",
        "p48-m3",
    ),
    (
        "setups/modular_fixture_plates.feature::Part-center WCS with probed reference-pin XY offset and opt-in probe macro header",
        "p48-m3",
    ),
    (
        "setups/modular_fixture_plates.feature::Probed dowel-pin WCS origin and setup-sheet G-code header callouts",
        "p48-m3",
    ),
    (
        "setups/modular_fixture_plates.feature::Vise-to-fixture-plate dowel flip workflow with localized facing and perimeter tabs",
        "p48-m3",
    ),
    (
        "setups/multi_model_shared_stock.feature::Saving and reloading a multi-model project and portable bundle preserves all part models, per-part placements, and inclusion states",
        "p48-m3",
    ),
    (
        "setups/patterned_model_instancing.feature::Create a mirrored part instance across an axis with valid outward geometry and generate gouge-free toolpaths",
        "p48-m3",
    ),
    (
        "setups/patterned_model_instancing.feature::Create a polar circular array of rotated part instances around a center point and update or clear the pattern cleanly",
        "p48-m3",
    ),
    (
        "setups/patterned_model_instancing.feature::Create a two-dimensional rectangular array of part instances with defined spacing and generate gouge-free toolpaths across all instances",
        "p48-m3",
    ),
    (
        "setups/per_setup_orientation_and_stock_placement.feature::Arbitrary rotated and translated stock orientation promotes volumetric simulation, clears oriented toolpaths, and round-trips in project files",
        "p48-m3",
    ),
    (
        "setups/per_setup_orientation_and_stock_placement.feature::Independent per-setup model orientation and placement across two setups with volumetric stock carryover and Undo",
        "p48-m3",
    ),
    (
        "setups/rotary_fixtures_and_plate_clamps.feature::Built-in 4th-axis rotary module fixtures protect headstock, chuck, and tailstock from collisions",
        "p48-m3",
    ),
    (
        "setups/rotary_fixtures_and_plate_clamps.feature::Metric modular fixture plate defaults to staggered combined holes, resolves friendly machine aliases, and balances clamps on opposite ends",
        "p48-m3",
    ),
    (
        "setups/rotary_setup_configuration.feature::Enabling a 4th-axis rotary setup establishes the rotary centerline, clearance radius, and chuck keep-out zone",
        "p48-m3",
    ),
    (
        "setups/sheet_nesting_and_shared_tabs.feature::Enforce grain-direction rotation rules during sheet nesting across locked, grain-parallel, orthogonal, and angle-step modes",
        "p48-m3",
    ),
    (
        "setups/stock_modes_and_validation.feature::Configuring fixed stock smaller than the part or with non-positive dimensions fails project validation",
        "p48-m3",
    ),
    (
        "setups/stock_modes_and_validation.feature::Configuring stock carryover to reference the same setup or a later setup fails project validation",
        "p48-m3",
    ),
    (
        "setups/wcs_alignment_and_pure2d_stock.feature::Aligning a setup work coordinate system to a planar face and linear edge on a tilted CAD model recovers exact part bounds and stock allowances",
        "p48-m3",
    ),
    (
        "setups/wcs_alignment_and_pure2d_stock.feature::Editing sketch geometry in a pure-2D fixed-box setup keeps stock and work coordinate system stationary while mapping sketch coordinates one-to-one",
        "p48-m3",
    ),
    (
        "sketches/hershey_fonts_snapping_and_picking.feature::Picking 2D sketch entities selects the targeted line, arc, circle, rectangle, and text entity accurately",
        "p48-m3",
    ),
    (
        "sketches/hershey_fonts_snapping_and_picking.feature::Placing lowercase, digit, and punctuation text in each built-in single-line engraving font produces open single-pass strokes",
        "p48-m3",
    ),
    (
        "sketches/hershey_fonts_snapping_and_picking.feature::Snapping a 2D sketch point locks accurately onto grid, origin, endpoint, midpoint, center, and circle quadrant targets",
        "p48-m3",
    ),
    (
        "sketches/sketch_primitives_and_vectors.feature::Authoring slot, regular-polygon, arc-polyline, and linear hole-grid sketch entities, moving and removing entities, and generating 2D toolpaths succeeds cleanly",
        "p48-m3",
    ),
    (
        "sketches/sketch_primitives_and_vectors.feature::Importing complex DXF drawings with arcs, splines, ellipses, and blocks and SVG drawings with nested groups and transforms yields machinable profiles",
        "p48-m3",
    ),
    // ── p48-m4 ──
    (
        "automation/cli_full_subcommand_parity.feature::Standalone command-line G-code verification exercises target comparison, tool libraries, inch fallback, arc center mode, strict failure exit, report output, and stock mesh export",
        "p48-m4",
    ),
    (
        "automation/cli_human_output_and_errors.feature::Command-line commands exit with clear non-zero errors for missing project files and unknown identifiers",
        "p48-m4",
    ),
    (
        "automation/cli_human_output_and_errors.feature::Command-line generation, simulation, advisor, backplot, and posting commands render human-readable terminal summaries",
        "p48-m4",
    ),
    (
        "automation/cli_human_output_and_errors.feature::Command-line project, setup, operation, measurement, and validation commands render human-readable terminal summaries",
        "p48-m4",
    ),
    (
        "automation/cli_human_output_and_errors.feature::Command-line tool, machine, post-processor, material, and sample catalog commands render human-readable terminal tables",
        "p48-m4",
    ),
    (
        "automation/cli_project_pipeline_and_profiles.feature::Command-line custom post-processor and machine profiles clone, edit, export, import, and protect built-in definitions",
        "p48-m4",
    ),
    (
        "automation/cli_project_pipeline_and_profiles.feature::Command-line project creation, property updates, machine swaps, shared keep-outs, and canonical saves persist accurately",
        "p48-m4",
    ),
    (
        "automation/cli_project_pipeline_and_profiles.feature::Command-line project validation, stock simulation metrology and ray probes, G-code builds, CAD reloads, and portable bundle round-trips succeed",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line operation authoring configures all machining strategies, heights, passes, tabs, rest machining, feed optimization, rotary modes, and selections",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line parametric workholding fixtures, modular fixture plates, and flip and soft-jaw wizards resolve with valid geometry",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line setup rotary kinematics, rigid model poses, per-part placements, and standalone model transforms persist accurately",
        "p48-m4",
    ),
    (
        "automation/cli_setup_op_workholding_commands.feature::Command-line setup stock modes, work coordinate origins, alignments, and stock carryover resolve and persist cleanly",
        "p48-m4",
    ),
    (
        "automation/cli_sketch_and_tool_commands.feature::Command-line 2D sketch authoring rejects invalid parameters and spindle-misaligned feature extraction",
        "p48-m4",
    ),
    (
        "automation/cli_sketch_and_tool_commands.feature::Command-line 2D sketch creation, primitive authoring, editing, rebuilding, and feature extraction persist accurately",
        "p48-m4",
    ),
    (
        "automation/cli_sketch_and_tool_commands.feature::Command-line cutting preset authoring, speeds-and-feeds calculation, preset matching, and Fusion library import report consistent parameters",
        "p48-m4",
    ),
    (
        "automation/mcp_and_cli_automation.feature::Automated CAM workflow authors, verifies, and posts a machining job over the local automation server",
        "p48-m4",
    ),
    (
        "automation/mcp_and_cli_automation.feature::Desktop automation inspects live session state, switches camera views, and captures a viewport preview",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation authors and edits parametric sketch shapes including rectangles, circles, slots, polygons, polylines, hole patterns, and engraved text",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation configures 4th-axis rotary setup parameters, stock shapes, work coordinate datums, and part poses accurately",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation places standard workholding fixtures with geometric telemetry and rejects invalid fixture dimensions",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation runs two-sided flip-jig, modular fixture-plate, and soft-jaw workholding wizards with printable jaw export",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation runs volumetric and heightfield stock simulation with ray probes, smooth preview, holding-tab checks, and machined stock export",
        "p48-m4",
    ),
    (
        "automation/mcp_executor_edge_coverage.feature::Local automation verifies multi-tool external G-code across box and cylindrical stock definitions and exports the machined stock mesh",
        "p48-m4",
    ),
    (
        "automation/mcp_full_surface_and_resources.feature::Automation resource catalog and guided machining prompt templates are discoverable and readable",
        "p48-m4",
    ),
    (
        "automation/mcp_full_surface_and_resources.feature::Core automation project, CAD inspection, measurement, reach, and sample catalog tools succeed cleanly",
        "p48-m4",
    ),
    (
        "automation/mcp_full_surface_and_resources.feature::Core automation setup, sketch, workholding, and keep-out tools manage machining job structure cleanly",
        "p48-m4",
    ),
    (
        "automation/mcp_full_surface_and_resources.feature::Core automation tool library, operation, advisor, backplot, bundle, and validation tools succeed cleanly",
        "p48-m4",
    ),
    (
        "automation/mcp_full_surface_and_resources.feature::Live desktop automation focuses browser items, selects models, focuses setup parts, and opens external G-code in backplot mode",
        "p48-m4",
    ),
    (
        "automation/mcp_http_sessions_and_errors.feature::Local automation server rejects malformed requests, unknown methods, invalid session tokens, disallowed browser origins, and non-local host headers",
        "p48-m4",
    ),
    (
        "automation/mcp_http_sessions_and_errors.feature::Local automation server returns structured errors for unopened projects, missing identifiers, unknown resources or prompts, and read-only write attempts",
        "p48-m4",
    ),
    // ── p48-m5 ──
    (
        "gui/app_shell_menus_and_picking.feature::Asynchronously loading valid and damaged project, CAD, mesh, and bundle files updates the workspace or reports clear errors",
        "p48-m5",
    ),
    (
        "gui/app_shell_menus_and_picking.feature::External automation controls focus workspace items, toggle viewport display modes, verify G-code backplot, and reject invalid requests",
        "p48-m5",
    ),
    (
        "gui/app_shell_menus_and_picking.feature::Picking faces, edges, loops, holes, sketches, holding tabs, measurements, and transform handles in the 3D viewport updates active targets",
        "p48-m5",
    ),
    (
        "gui/app_shell_menus_and_picking.feature::Switching workspace dock panes, inspector modes, machinability diagnostics, and backplot views renders cleanly",
        "p48-m5",
    ),
    (
        "gui/browser_controls_and_menus.feature::Hovering over keep-out and setup rows in the Project Browser keeps status controls stationary and places Delete leftmost",
        "p48-m5",
    ),
    (
        "gui/browser_controls_and_menus.feature::Project Browser context menu actions apply or suppress keep-out regions, duplicate setups and fixtures, and sync tools from the machine library with Undo",
        "p48-m5",
    ),
    (
        "gui/browser_controls_and_menus.feature::Renaming an item inline in the Project Browser commits on Enter, cancels on Escape, and supports atomic Undo",
        "p48-m5",
    ),
    (
        "gui/desktop_camera_navigation_and_panels.feature::Drawing rectangle, circle, slot, polygon, and bolt-circle shapes interactively in the 2D sketch editor builds valid sketch geometry",
        "p48-m5",
    ),
    (
        "gui/desktop_camera_navigation_and_panels.feature::Navigating the Project Browser tree with keyboard arrows, expand, collapse, rename, and delete shortcuts updates focus safely",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Interactive Soft Jaw, Fixture Plate, and Vector Import wizard option toggles update previews cleanly",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Offscreen 3D viewport renders rotary sector previews, GPU heightfield and cylindrical stock, specialty cutter meshes, and measurement HUD cards",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Operation Inspector renders indexed 3+1, undercut, dovetail, 3D deburr, and feed-optimization cards cleanly",
        "p48-m5",
    ),
    (
        "gui/desktop_toolbar_overlays_and_panels_p45.feature::Standalone G-Code Backplot Inspector stock modes and G-Code Preview controls operate accurately",
        "p48-m5",
    ),
    (
        "gui/formula_functions_and_imperial_units.feature::Switching display units to imperial formats feedrate, surface speed, chipload, and area accurately",
        "p48-m5",
    ),
    (
        "gui/gui_mcp_bridge_workflows.feature::An external automation agent creates and edits setups, operations, fixtures, and keep-out regions on the live workspace with Undo and Redo",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Managing cutters, geometry, material cutting presets, and tool library import inside the Tool Library dialog persists changes with Undo",
        "p48-m5",
    ),
    (
        "gui/inspectors_and_modals.feature::Navigating Setup Inspector stock, heights, fixtures, fixture-plate grid, rotary, and part-placement tabs updates setup configuration cleanly",
        "p48-m5",
    ),
    (
        "gui/machine_switch_tool_swap.feature::Switching the target CNC machine proposes compatible tool replacements and applies the swap atomically",
        "p48-m5",
    ),
    (
        "gui/nesting_patterns_and_shared_tabs_ui.feature::Create rectangular, polar, and mirrored part instances from the Setup Inspector pattern controls and revert with undo",
        "p48-m5",
    ),
    (
        "gui/operation_inspector_tabs_and_passes.feature::Configuring 2.5D milling, drilling, threading, chamfer, engraving, and undercut passes in the Operation Inspector Passes tab updates strategy parameters cleanly",
        "p48-m5",
    ),
    (
        "gui/operation_inspector_tabs_and_passes.feature::Configuring 3D surfacing, 3D deburring, 4th-axis rotary passes, Z-heights, and linking in the Operation Inspector updates operation settings cleanly",
        "p48-m5",
    ),
    (
        "gui/operation_inspector_tabs_and_passes.feature::Configuring cutting area boundaries, rotary axial windows, and keep-out regions in the Operation Inspector Geometry tab updates boundary settings cleanly",
        "p48-m5",
    ),
    (
        "gui/operation_inspector_tabs_and_passes.feature::Selecting cutters, switching material presets, and editing coupled speeds and feeds in the Operation Inspector Tool tab updates cutting parameters cleanly",
        "p48-m5",
    ),
    (
        "gui/project_session_and_measurement.feature::Closing or replacing a project with unsaved edits prompts for confirmation and clears the prompt once saved",
        "p48-m5",
    ),
    (
        "gui/project_session_and_measurement.feature::Measuring the vertical distance between two planar faces in the 3D viewport lets the machinist apply the measured depth to an operation's bottom height with Undo",
        "p48-m5",
    ),
    (
        "gui/settings_machine_gcode_and_simulation_ui.feature::Browsing, cloning, customizing, applying, and deleting a custom machine profile in Machine Manager works cleanly",
        "p48-m5",
    ),
    (
        "gui/settings_machine_gcode_and_simulation_ui.feature::Capturing extended 3D viewport snapshots renders daylight ghost-part, fixture-plate grid, rotary sector, and active transform handle highlights",
        "p48-m5",
    ),
    (
        "gui/settings_machine_gcode_and_simulation_ui.feature::Driving playback controls, scrubbing modes, tolerances, and metrology cards in the Simulation panel updates timeline state",
        "p48-m5",
    ),
    (
        "gui/setup_inspector_tabs_and_fixtures.feature::Adding, configuring, duplicating, and removing standard and catalog workholding fixtures in the Setup Inspector manages fixture geometry cleanly",
        "p48-m5",
    ),
    (
        "gui/setup_inspector_tabs_and_fixtures.feature::Configuring WCS orientation, origin anchors, target bodies, and probed-pin datum in the Setup Inspector updates work coordinates cleanly",
        "p48-m5",
    ),
    (
        "gui/setup_inspector_tabs_and_fixtures.feature::Configuring a modular fixture plate, dowel pins, and bolt-down clamps in the Setup Inspector validates and snaps grid hardware cleanly",
        "p48-m5",
    ),
    (
        "gui/setup_inspector_tabs_and_fixtures.feature::Managing multi-part inclusion, XY arrangement, and per-part placement in the Setup Inspector updates setup parts independently",
        "p48-m5",
    ),
    (
        "gui/setup_inspector_tabs_and_fixtures.feature::Switching raw stock modes, alignment options, and stock carryover in the Setup Inspector updates stock configuration cleanly",
        "p48-m5",
    ),
    (
        "gui/tabbed_multi_project_workspace.feature::Closing a clean tab closes it immediately, closing a tab with unsaved changes prompts to save, discard, or cancel, and closing the final open tab returns the main window to the Welcome screen",
        "p48-m5",
    ),
    (
        "gui/tabbed_multi_project_workspace.feature::Closing all open tabs guides unsaved tabs safely, returns the main window to the Welcome screen, and keeps the tab bar height-stable without missing glyphs across Light and Dark themes",
        "p48-m5",
    ),
    (
        "gui/tabbed_multi_project_workspace.feature::Opening multiple projects creates separate workspace tabs and switching between them isolates active selection, undo history, and 3D viewport geometry",
        "p48-m5",
    ),
    (
        "gui/tool_library_and_browser_context_menus.feature::Filtering tools, cloning built-in cutters, managing derived material presets, and guarding in-use tool deletion in the Tool Library works cleanly",
        "p48-m5",
    ),
    (
        "gui/tool_library_and_browser_context_menus.feature::Invoking Project Browser context menus on Project, Models, Sketches, Sketch Entities, Keep-Out Regions, and Tools performs each action cleanly",
        "p48-m5",
    ),
    (
        "gui/undo_redo_document_history.feature::Undoing and redoing document edits restores prior project states and clears redo history after a new edit",
        "p48-m5",
    ),
    (
        "gui/workholding_wizards_and_sketch_editor.feature::Editing 2D sketch primitives, typography modes, layers, construction flags, and quick operations updates regions cleanly",
        "p48-m5",
    ),
    (
        "gui/workspace_polish_and_status_bar.feature::Sample Projects Gallery displays preview thumbnails for every built-in sample while keeping dialog dimensions stable across filters",
        "p48-m5",
    ),
    (
        "gui/workspace_shortcuts_and_gizmos.feature::Command Palette, global keyboard shortcuts, menus, toolbar, Shortcuts Cheatsheet, About dialog, and Escape cancellation cascade respond reliably",
        "p48-m5",
    ),
    (
        "gui/workspace_shortcuts_and_gizmos.feature::Dragging a placed part with the 3D translate and rotate transform gizmo supports snap, snap-bypass, single atomic Undo, and Keep-Out Inspector clearance edits",
        "p48-m5",
    ),
    (
        "gui/workspace_shortcuts_and_gizmos.feature::Viewport overlays support picking stock corners on the 27-point origin overlay, orienting via ViewCube, inspecting the reach legend, and placing manual holding tabs interactively",
        "p48-m5",
    ),
];

#[test]
fn when_complexity_ceiling() {
    const MAX_WHEN_STEPS: usize = 2;
    const MAX_WHEN_WORDS: usize = 22;
    const MAX_WHEN_COMMAS: usize = 2;

    let mut offending: BTreeMap<&'static str, String> = BTreeMap::new();
    for sc in ALL_SCENARIOS {
        let when_steps: Vec<&str> = sc
            .steps
            .iter()
            .filter(|s| s.kind == StepKind::When)
            .map(|s| s.text)
            .collect();
        let mut reasons = Vec::new();
        if when_steps.len() > MAX_WHEN_STEPS {
            reasons.push(format!(
                "when_count={} (> {MAX_WHEN_STEPS})",
                when_steps.len()
            ));
        }
        for step in when_steps {
            let words = step.split_whitespace().count();
            let commas = step.matches(',').count();
            if words > MAX_WHEN_WORDS {
                reasons.push(format!(
                    "words={words} (> {MAX_WHEN_WORDS}) in `When {step}`"
                ));
            }
            if commas > MAX_WHEN_COMMAS {
                reasons.push(format!(
                    "commas={commas} (> {MAX_WHEN_COMMAS}) in `When {step}`"
                ));
            }
        }
        if !reasons.is_empty() {
            offending.insert(sc.id, reasons.join("; "));
        }
    }
    assert_scenario_allowlist(
        "when_complexity_ceiling",
        &offending,
        WHEN_COMPLEXITY_ALLOWLIST,
    );
}

#[test]
fn all_scenario_variables_declared() {
    // Zero allowlist entries from Day 1: every `$<name>` / `$(<expr>)` token in any step MUST
    // be declared by an earlier `Given a variable "<name>" ...` step in the same scenario, with
    // zero duplicate declarations and valid arithmetic syntax.
    let mut violations = Vec::new();
    for sc in ALL_SCENARIOS {
        let mut declared: BTreeSet<String> = BTreeSet::new();
        for (idx, step) in sc.steps.iter().enumerate() {
            if step.kind == StepKind::Given
                && let Some(decl) = parse_var_decl_step(step.text)
            {
                let name = decl.name().to_string();
                if !declared.insert(name.clone()) {
                    violations.push(format!(
                        "{} step #{}: duplicate declaration of variable `${name}`",
                        sc.id,
                        idx + 1
                    ));
                }
                continue;
            }
            match extract_var_references(step.text) {
                Ok(refs) => {
                    for var_name in refs {
                        if !declared.contains(&var_name) {
                            violations.push(format!(
                                "{} step #{} (`{} {}`): undeclared variable `${var_name}`",
                                sc.id,
                                idx + 1,
                                step.kind,
                                step.text
                            ));
                        }
                    }
                }
                Err(err) => {
                    violations.push(format!(
                        "{} step #{} (`{} {}`): invalid variable expression: {err}",
                        sc.id,
                        idx + 1,
                        step.kind,
                        step.text
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "Scenario variable declaration audit failed ({}):\n  - {}",
        violations.len(),
        violations.join("\n  - ")
    );
}
