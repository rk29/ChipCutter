//! CNC machine definitions, built-in machine catalogs (`generic`, `milo-1.5`, `milo-2.0`,
//! `voron-cascade`, `carvera`, `carvera-air`, `carvera-z1`), and upgrade-safe `.machine.toml`
//! user configuration storage (`chip-machines`).

pub(crate) mod builtin_machines;
pub(crate) mod catalog;
pub mod commands;
pub(crate) mod machine;

pub use builtin_machines::{
    CARVERA_MACHINE_ID, builtin_carvera_air_machine, builtin_carvera_machine,
    builtin_carvera_z1_machine, builtin_milo_1_5_machine,
};
pub use catalog::{GlobalToolCatalog, build_global_tool_catalog, builtin_global_tool_ids};
pub use chip_tools::{MachineRef, PostProfileRef, ProfileRefError};
pub use commands::{
    MachineLibraryCommand, MachineLibraryError, MachineLibraryOutcome, MachineLibrarySession,
};
pub use machine::{
    DEFAULT_MACHINE_ID, MachineDefinition, MachineKinematicsSpec, MachineLimitViolation,
    MachineLimitViolationKind, MachineRotaryDefaults, MachineSpindleSpec, MachineStorageError,
    MachineToolChangeKind, PostSwitchGCodeDivergence, PostSwitchGCodePolicy,
    allocate_unique_custom_machine_id, builtin_generic_machine, builtin_machine_definitions,
    check_post_switch_gcode_divergence, clone_machine_definition, delete_user_machine,
    delete_user_machine_in, export_machine_to_path, import_machine_from_path,
    import_machine_from_path_in, is_builtin_machine_id, load_available_machines,
    load_available_machines_in, resolve_machine_definition,
    resolve_machine_definition_cli_override, resolve_machine_definition_cli_override_in,
    resolve_machine_definition_in, save_user_machine, save_user_machine_in, user_machines_dir,
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::approx_eq;
    use chip_tools::CutterGeometry;

    use super::{
        builtin_machines::{
            CARVERA_AIR_MACHINE_ID, CARVERA_Z1_MACHINE_ID, MILO_1_5_MACHINE_ID,
            MILO_2_0_MACHINE_ID, VORON_CASCADE_MACHINE_ID,
        },
        machine::BUILTIN_MACHINE_IDS,
        *,
    };

    #[test]
    fn machine_definition_roundtrips_validates_bounds_auto_disambiguates_import_and_deletes() {
        let generic = builtin_generic_machine();

        // Deterministic TOML roundtrip
        let toml_1 = generic.to_toml_string().unwrap();
        let parsed = MachineDefinition::from_toml_str(&toml_1).unwrap();
        assert!(!parsed.is_builtin);
        let toml_2 = parsed.to_toml_string().unwrap();
        assert_eq!(toml_1, toml_2);

        // Validation catches inverted RPM range & zero Z travel
        let mut bad = parsed.clone();
        bad.spindle.min_rpm = 25_000.0;
        bad.spindle.max_rpm = 10_000.0;
        assert!(matches!(
            bad.validate(),
            Err(MachineStorageError::Validation { .. })
        ));
        bad.spindle.min_rpm = 1_000.0;
        bad.travel_mm.z_mm = 0.0;
        assert!(matches!(
            bad.validate(),
            Err(MachineStorageError::Validation { .. })
        ));

        let tmp = std::env::temp_dir().join(format!(
            "chipcutter_machine_storage_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let user_dir = tmp.join("user_machines");
        std::fs::create_dir_all(&user_dir).unwrap();

        // Export built-in -> import auto-disambiguates away from reserved built-in ID
        let share_file = tmp.join("shared_generic.machine.toml");
        export_machine_to_path(&generic, &share_file).unwrap();
        let existing_ids: Vec<String> = load_available_machines_in(Some(&user_dir), None)
            .into_iter()
            .map(|m| m.id)
            .collect();
        let imported =
            import_machine_from_path_in(&share_file, &user_dir, &existing_ids, None).unwrap();
        assert_eq!(imported.id, "generic-custom");
        assert!(!imported.is_builtin);
        assert_eq!(imported.tools.len(), generic.tools.len());

        // Second import without override allocates next unique suffix (`generic-2`)
        let mut existing_ids_2 = existing_ids;
        existing_ids_2.push(imported.id.clone());
        let imported_2 =
            import_machine_from_path_in(&share_file, &user_dir, &existing_ids_2, None).unwrap();
        assert_eq!(imported_2.id, "generic-2");

        // Deleting custom machine works cleanly
        delete_user_machine_in("generic-custom", &user_dir).unwrap();
        assert!(resolve_machine_definition_in("generic-custom", Some(&user_dir), None).is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn builtin_machines_validate_conform_to_spindle_and_feed_limits_and_match_reference_toml() {
        let builtins = builtin_machine_definitions();
        let ids: Vec<&str> = builtins.iter().map(|m| m.id.as_str()).collect();
        let expected_ids = vec![
            DEFAULT_MACHINE_ID,
            MILO_1_5_MACHINE_ID,
            MILO_2_0_MACHINE_ID,
            VORON_CASCADE_MACHINE_ID,
            CARVERA_MACHINE_ID,
            CARVERA_AIR_MACHINE_ID,
            CARVERA_Z1_MACHINE_ID,
        ];
        assert_eq!(ids, expected_ids);
        assert_eq!(BUILTIN_MACHINE_IDS, expected_ids.as_slice());

        let repo_machines_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../machines");

        for m in &builtins {
            assert!(m.is_builtin);
            assert!(is_builtin_machine_id(&m.id));
            m.validate().unwrap();
            assert!(
                !m.tools.is_empty(),
                "machine '{}' must have starter tools",
                m.id
            );

            // Every cutting preset on every tool must sit strictly inside the machine's RPM, feed, & collet envelope!
            let mut seen_tool_ids = std::collections::BTreeSet::new();
            let mut seen_tool_numbers = std::collections::BTreeSet::new();
            for tool in &m.tools {
                assert!(
                    seen_tool_ids.insert(tool.id.0.as_str()),
                    "duplicate tool id '{}' on '{}'",
                    tool.id.0,
                    m.id
                );
                assert!(
                    seen_tool_numbers.insert(tool.tool_number),
                    "duplicate tool_number {} on '{}'",
                    tool.tool_number,
                    m.id
                );
                if !matches!(tool.geometry, CutterGeometry::FaceMill { .. })
                    && !m.spindle.supported_shank_diameters_mm.is_empty()
                {
                    let shank = tool.geometry.shank_diameter_mm();
                    assert!(
                        m.spindle
                            .supported_shank_diameters_mm
                            .iter()
                            .any(|&d| approx_eq(d, shank, 1e-3)),
                        "tool '{}' on '{}' has shank {} mm not in supported_shank_diameters_mm {:?}",
                        tool.name,
                        m.id,
                        shank,
                        m.spindle.supported_shank_diameters_mm
                    );
                }
                assert!(
                    !tool.presets.is_empty(),
                    "tool '{}' on '{}' must have presets",
                    tool.name,
                    m.id
                );
                for preset in &tool.presets {
                    assert!(
                        preset.spindle_rpm >= m.spindle.min_rpm - 0.5
                            && preset.spindle_rpm <= m.spindle.max_rpm + 0.5,
                        "preset '{}' on '{}' ({}) has RPM {:.1} outside [{}, {}]",
                        preset.name,
                        tool.name,
                        m.id,
                        preset.spindle_rpm,
                        m.spindle.min_rpm,
                        m.spindle.max_rpm
                    );
                    assert!(
                        preset.cutting_feed_mm_min <= m.kinematics.max_cut_feed_xy_mm_min + 0.5,
                        "preset '{}' on '{}' ({}) has XY feed {:.1} > max {:.1}",
                        preset.name,
                        tool.name,
                        m.id,
                        preset.cutting_feed_mm_min,
                        m.kinematics.max_cut_feed_xy_mm_min
                    );
                    assert!(
                        preset.plunge_feed_mm_min <= m.kinematics.max_cut_feed_z_mm_min + 0.5,
                        "preset '{}' on '{}' ({}) has Z plunge {:.1} > max {:.1}",
                        preset.name,
                        tool.name,
                        m.id,
                        preset.plunge_feed_mm_min,
                        m.kinematics.max_cut_feed_z_mm_min
                    );
                }
            }

            // Reference `machines/<id>.machine.toml` stays byte-for-byte synced with embedded built-ins
            let ref_path = repo_machines_dir.join(format!("{}.machine.toml", m.id));
            let expected_toml = m.to_toml_string().unwrap();
            let on_disk = std::fs::read_to_string(&ref_path)
                .unwrap_or_else(|e| panic!("missing reference {}: {e}", ref_path.display()))
                .replace("\r\n", "\n");
            assert_eq!(
                on_disk,
                expected_toml,
                "reference {} drifted from built-in definition",
                ref_path.display()
            );
        }

        // Verify installed-bundle resolution & read-only protection works from an empty temp directory
        let empty =
            std::env::temp_dir().join(format!("chipcutter_empty_machines_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&empty);
        for id in &expected_ids {
            let resolved = resolve_machine_definition_in(id, Some(&empty), None).unwrap();
            assert_eq!(resolved.id, *id);
            assert!(resolved.is_builtin);
            assert!(matches!(
                save_user_machine_in(&resolved, &empty),
                Err(MachineStorageError::BuiltInReadOnly { .. })
            ));
            assert!(matches!(
                delete_user_machine_in(id, &empty),
                Err(MachineStorageError::BuiltInReadOnly { .. })
            ));
        }
        let resolved_milo_path = repo_machines_dir.join("milo-1.5.machine.toml");
        assert!(
            resolve_machine_definition_in(
                &resolved_milo_path.display().to_string(),
                Some(&empty),
                None,
            )
            .is_err(),
            "ID-only resolve_machine_definition_in must not read arbitrary file paths"
        );
        let cli_loaded = resolve_machine_definition_cli_override_in(
            &resolved_milo_path.display().to_string(),
            Some(&empty),
            None,
        )
        .unwrap();
        assert_eq!(cli_loaded.id, MILO_1_5_MACHINE_ID);
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[test]
    fn makera_machines_include_complete_essential_extended_bit_set() {
        let makera_machines = [
            builtin_carvera_machine(),
            builtin_carvera_air_machine(),
            builtin_carvera_z1_machine(),
        ];

        for machine in &makera_machines {
            machine.validate().unwrap();
            assert_eq!(
                machine.tools.len(),
                28,
                "Makera machine '{}' must include all 28 unique cutters from the Essential Milling Bit Set (Extended + T27/T28 tapered bits)",
                machine.id
            );

            for tool in &machine.tools {
                assert!(
                    approx_eq(tool.geometry.shank_diameter_mm(), 3.175, 1e-6),
                    "tool '{}' on '{}' must use a 3.175mm (1/8\") shank",
                    tool.name,
                    machine.id
                );
            }

            let flats: Vec<_> = machine
                .tools
                .iter()
                .filter(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
                .collect();
            assert_eq!(flats.len(), 9, "'{}' flat/corn count", machine.id);
            let single_flute_flats: Vec<(f64, f64)> = flats
                .iter()
                .filter_map(|t| match t.geometry {
                    CutterGeometry::FlatEndmill {
                        diameter_mm,
                        flute_length_mm,
                        flutes: 1,
                        ..
                    } => Some((diameter_mm, flute_length_mm)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                single_flute_flats,
                vec![
                    (3.175, 12.0),
                    (3.175, 25.0),
                    (2.0, 8.0),
                    (1.0, 3.0),
                    (3.175, 42.0),
                ]
            );
            let corn_diameters: Vec<f64> = flats
                .iter()
                .filter_map(|t| match t.geometry {
                    CutterGeometry::FlatEndmill {
                        diameter_mm,
                        flutes: 2,
                        ..
                    } => Some(diameter_mm),
                    _ => None,
                })
                .collect();
            assert_eq!(corn_diameters, vec![0.6, 1.0, 2.0, 3.0]);

            let balls: Vec<(f64, f64)> = machine
                .tools
                .iter()
                .filter_map(|t| match t.geometry {
                    CutterGeometry::BallEndmill {
                        diameter_mm,
                        flute_length_mm,
                        flutes: 2,
                        ..
                    } => Some((diameter_mm, flute_length_mm)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                balls,
                vec![
                    (3.175, 10.0),
                    (2.0, 6.0),
                    (1.0, 3.0),
                    (3.175, 22.0),
                    (2.0, 12.0),
                    (1.0, 4.0),
                ]
            );

            let chamfers: Vec<(f64, f64, u32)> = machine
                .tools
                .iter()
                .filter_map(|t| match t.geometry {
                    CutterGeometry::ChamferMill {
                        included_angle_deg,
                        tip_diameter_mm,
                        flutes,
                        ..
                    } => Some((included_angle_deg, tip_diameter_mm, flutes)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                chamfers,
                vec![
                    (30.0, 0.2, 1),
                    (60.0, 0.1, 1),
                    (90.0, 0.1, 2),
                    (30.0, 0.3, 1),
                    (20.0, 0.1, 1),
                ]
            );

            let tapered_balls: Vec<(f64, f64, f64, u32)> = machine
                .tools
                .iter()
                .filter_map(|t| match t.geometry {
                    CutterGeometry::TaperedBallEndmill {
                        tip_diameter_mm,
                        taper_angle_deg,
                        flute_length_mm,
                        flutes,
                        ..
                    } => Some((tip_diameter_mm, taper_angle_deg, flute_length_mm, flutes)),
                    _ => None,
                })
                .collect();
            assert_eq!(tapered_balls, vec![(1.0, 5.0, 15.0, 2)]);

            let drills: Vec<f64> = machine
                .tools
                .iter()
                .filter_map(|t| match t.geometry {
                    CutterGeometry::TwistDrill { diameter_mm, .. } => Some(diameter_mm),
                    _ => None,
                })
                .collect();
            assert_eq!(drills, vec![1.0, 2.0, 2.5, 3.0]);

            let thread_mills: Vec<(f64, f64, f64)> = machine
                .tools
                .iter()
                .filter_map(|t| match t.geometry {
                    CutterGeometry::ThreadMill {
                        diameter_mm,
                        pitch_mm,
                        neck_length_mm,
                        ..
                    } => Some((diameter_mm, pitch_mm, neck_length_mm)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                thread_mills,
                vec![(2.42, 0.5, 9.0), (3.15, 0.7, 12.0), (4.0, 0.8, 15.0)]
            );
        }
    }

    #[test]
    fn match_best_preset_prefers_6063_on_carvera_1fl_oflutes() {
        use chip_tools::{
            ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, CoolantMode, HARDWOOD_PLYWOOD_ID,
            ProjectMaterialSelection, match_best_preset_for_material, resolve_workpiece_material,
        };

        let al6063 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
            ALUMINUM_6063_T5_ID,
        )));
        let al6061 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
            ALUMINUM_6061_T6_ID,
        )));
        let wood = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
            HARDWOOD_PLYWOOD_ID,
        )));

        for machine in [
            builtin_carvera_machine(),
            builtin_carvera_air_machine(),
            builtin_carvera_z1_machine(),
        ] {
            let t1 = machine.tools.iter().find(|t| t.tool_number == 1).unwrap();
            let t2 = machine.tools.iter().find(|t| t.tool_number == 2).unwrap();
            let t3 = machine.tools.iter().find(|t| t.tool_number == 3).unwrap();
            let t4 = machine.tools.iter().find(|t| t.tool_number == 4).unwrap();

            for t in [t1, t2, t3, t4] {
                let p6063 = match_best_preset_for_material(t, &al6063).unwrap();
                assert!(
                    p6063.material.contains("6063"),
                    "machine '{}' T{} must pick 6063 preset for aluminum-6063-t5, got '{}'",
                    machine.id,
                    t.tool_number,
                    p6063.name
                );
                assert_eq!(p6063.coolant_override, Some(CoolantMode::AirBlast));

                let p6061 = match_best_preset_for_material(t, &al6061).unwrap();
                assert!(
                    p6061.material.contains("6061"),
                    "machine '{}' T{} must keep picking 6061 preset for aluminum-6061-t6, got '{}'",
                    machine.id,
                    t.tool_number,
                    p6061.name
                );
            }

            let t2_6061 = match_best_preset_for_material(t2, &al6061).unwrap();
            let t2_6063 = match_best_preset_for_material(t2, &al6063).unwrap();
            assert!(t2_6063.default_stepdown_mm < t2_6061.default_stepdown_mm);
            assert!(t2_6063.default_stepover_mm < t2_6061.default_stepover_mm);

            let t1_wood = match_best_preset_for_material(t1, &wood).unwrap();
            assert!(t1_wood.id.ends_with("_wood"));
        }
    }

    #[test]
    fn all_builtin_machine_presets_have_canonical_material_ids_names_and_consistent_feeds() {
        use chip_tools::{
            ACETAL_DELRIN_ID, ACRYLIC_PMMA_ID, ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID,
            BRASS_C360_ID, EPOXY_TOOLING_BOARD_ID, HARDWOOD_PLYWOOD_ID, MACHINABLE_WAX_ID,
            PresetMatchQuality, builtin_workpiece_material_by_id, feed_from_chipload,
            match_best_preset_with_quality,
        };

        for machine in builtin_machine_definitions() {
            for tool in &machine.tools {
                let flutes = tool.geometry.flutes();
                assert!(
                    !tool.presets.is_empty(),
                    "machine '{}' tool '{}' must have at least one preset",
                    machine.id,
                    tool.id.0
                );
                for preset in &tool.presets {
                    let mat_id = preset.material_id.as_deref().unwrap_or_else(|| {
                        panic!(
                            "machine '{}' tool '{}' preset '{}' is missing canonical material_id",
                            machine.id, tool.id.0, preset.id
                        )
                    });
                    let profile = builtin_workpiece_material_by_id(mat_id).unwrap_or_else(|| {
                        panic!(
                            "machine '{}' tool '{}' preset '{}' has unknown material_id '{}'",
                            machine.id, tool.id.0, preset.id, mat_id
                        )
                    });
                    assert_eq!(
                        preset.material, profile.name,
                        "machine '{}' tool '{}' preset '{}' material name '{}' must match canonical '{}'",
                        machine.id, tool.id.0, preset.id, preset.material, profile.name
                    );
                    let expected_feed =
                        feed_from_chipload(preset.spindle_rpm, flutes, preset.chipload_mm_tooth);
                    assert!(
                        (preset.cutting_feed_mm_min - expected_feed).abs() <= 1e-3,
                        "machine '{}' tool '{}' preset '{}' feed {:.4} != rpm*flutes*fz {:.4}",
                        machine.id,
                        tool.id.0,
                        preset.id,
                        preset.cutting_feed_mm_min,
                        expected_feed
                    );
                    assert!(
                        preset.spindle_rpm >= machine.spindle.min_rpm - 0.5
                            && preset.spindle_rpm <= machine.spindle.max_rpm + 0.5,
                        "machine '{}' tool '{}' preset '{}' RPM {:.1} outside [{}, {}]",
                        machine.id,
                        tool.id.0,
                        preset.id,
                        preset.spindle_rpm,
                        machine.spindle.min_rpm,
                        machine.spindle.max_rpm
                    );
                }
            }
        }

        // Verify high-value material coverage on Carvera primary cutters (T1 & T5)
        for carvera in [
            builtin_carvera_machine(),
            builtin_carvera_air_machine(),
            builtin_carvera_z1_machine(),
        ] {
            for tnum in [1, 5] {
                let tool = carvera
                    .tools
                    .iter()
                    .find(|t| t.tool_number == tnum)
                    .unwrap();
                for mat_id in [
                    ALUMINUM_6061_T6_ID,
                    ALUMINUM_6063_T5_ID,
                    BRASS_C360_ID,
                    ACETAL_DELRIN_ID,
                    ACRYLIC_PMMA_ID,
                    HARDWOOD_PLYWOOD_ID,
                    EPOXY_TOOLING_BOARD_ID,
                    MACHINABLE_WAX_ID,
                ] {
                    let profile = builtin_workpiece_material_by_id(mat_id).unwrap();
                    let matched = match_best_preset_with_quality(tool, &profile).unwrap();
                    assert_eq!(
                        matched.quality,
                        PresetMatchQuality::Exact,
                        "machine '{}' T{} must have Exact preset for '{}'",
                        carvera.id,
                        tnum,
                        mat_id
                    );
                }
            }
        }

        // Verify Milo & Voron Cascade primary endmills cover 6061, 6063-T5, and Brass C360
        for machine in [
            builtin_milo_1_5_machine(),
            builtin_machines::builtin_milo_2_0_machine(),
            builtin_machines::builtin_voron_cascade_machine(),
        ] {
            for tnum in [1, 2, 3] {
                let tool = machine
                    .tools
                    .iter()
                    .find(|t| t.tool_number == tnum)
                    .unwrap();
                for mat_id in [ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, BRASS_C360_ID] {
                    let profile = builtin_workpiece_material_by_id(mat_id).unwrap();
                    let matched = match_best_preset_with_quality(tool, &profile).unwrap();
                    assert_eq!(
                        matched.quality,
                        PresetMatchQuality::Exact,
                        "machine '{}' T{} must have Exact preset for '{}'",
                        machine.id,
                        tnum,
                        mat_id
                    );
                }
            }
        }
    }

    #[test]
    fn global_tool_catalog_aggregates_all_builtins_and_user_tools_across_machine_switches() {
        use chip_tools::{
            ToolId, ToolLibrary, default_starter_tool_library, starter_undercut_tools,
        };

        let machines = builtin_machine_definitions();
        let starter = default_starter_tool_library();
        let undercuts = starter_undercut_tools();

        // Build a user global library with one custom tool AND one attempted built-in shadow
        let mut custom_tool = starter.tools[0].clone();
        custom_tool.id = ToolId("user_custom_8mm_3fl".to_string());
        custom_tool.tool_number = 42;
        custom_tool.name = "User Custom 8mm 3FL Endmill".to_string();

        let mut shadow_attempt = starter.tools[0].clone();
        shadow_attempt.name = "TAMPERED BUILTIN".to_string();

        let user_lib = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "User Global Tools".to_string(),
            tools: vec![custom_tool.clone(), shadow_attempt],
        };

        let cat_generic = build_global_tool_catalog(Some(&user_lib), &machines, Some("generic"));
        let cat_carvera = build_global_tool_catalog(Some(&user_lib), &machines, Some("CARVERA"));
        let cat_milo = build_global_tool_catalog(Some(&user_lib), &machines, Some("milo-1.5"));
        let cat_default = build_global_tool_catalog(Some(&user_lib), &machines, None);
        let cat_unknown =
            build_global_tool_catalog(Some(&user_lib), &machines, Some("nonexistent-machine"));

        // Switching machines never drops any tool from the global catalog
        assert_eq!(cat_generic.library.tools, cat_carvera.library.tools);
        assert_eq!(cat_generic.library.tools, cat_milo.library.tools);
        assert_eq!(cat_generic.library.tools, cat_default.library.tools);
        assert_eq!(cat_generic.library.tools, cat_unknown.library.tools);

        // User tool is present and tagged as user-owned (not built-in)
        assert!(cat_carvera.library.tool(&custom_tool.id).is_some());
        assert!(cat_carvera.is_user_tool(&custom_tool.id));
        assert!(!cat_carvera.is_builtin(&custom_tool.id));
        assert!(!cat_carvera.is_preferred(&custom_tool.id));

        // Built-in tool is strictly read-only and was NOT shadowed by `shadow_attempt`
        let t1_id = &starter.tools[0].id;
        assert_eq!(
            cat_carvera.library.tool(t1_id).unwrap().name,
            starter.tools[0].name
        );
        assert!(cat_carvera.is_builtin(t1_id));
        assert!(!cat_carvera.is_user_tool(t1_id));

        // Undercut starters and all machines' starter tools are always present
        for u in &undercuts {
            assert!(cat_carvera.library.tool(&u.id).is_some());
            assert!(cat_carvera.is_builtin(&u.id));
        }
        let all_builtin_ids = builtin_global_tool_ids();
        assert_eq!(cat_carvera.builtin_tool_ids, all_builtin_ids);
        for m in &machines {
            for t in &m.tools {
                assert!(cat_carvera.library.tool(&t.id).is_some());
                assert!(cat_carvera.is_builtin(&t.id));
            }
        }

        // Preferred tool sets match each active machine accurately
        let generic_m = builtin_generic_machine();
        let carvera_m = builtin_carvera_machine();
        let milo_m = builtin_milo_1_5_machine();
        assert_eq!(
            cat_generic.preferred_tool_ids,
            generic_m.preferred_tool_ids()
        );
        assert_eq!(
            cat_default.preferred_tool_ids,
            generic_m.preferred_tool_ids()
        );
        assert_eq!(
            cat_carvera.preferred_tool_ids,
            carvera_m.preferred_tool_ids()
        );
        assert_eq!(cat_milo.preferred_tool_ids, milo_m.preferred_tool_ids());
        assert!(cat_unknown.preferred_tool_ids.is_empty());

        assert_eq!(cat_carvera.preferred_tools().len(), carvera_m.tools.len());
        assert_eq!(
            cat_carvera.preferred_tools().len() + cat_carvera.other_tools().len(),
            cat_carvera.library.tools.len()
        );
    }

    #[test]
    fn makera_z1_display_name_and_alias_resolution_without_shadowing_custom_user_machine() {
        let z1 = builtin_carvera_z1_machine();
        assert_eq!(z1.id, CARVERA_Z1_MACHINE_ID);
        assert_eq!(z1.name, "Makera Z1");

        let tmp = std::env::temp_dir().join(format!(
            "chipcutter_makera_z1_alias_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let user_dir = tmp.join("machines");
        std::fs::create_dir_all(&user_dir).unwrap();

        // Friendly alias resolves to canonical built-in `"carvera-z1"` (case-insensitive)
        for alias in ["makera-z1", "MAKERA-Z1", " Makera-Z1 "] {
            let resolved = resolve_machine_definition_in(alias, Some(&user_dir), None).unwrap();
            assert_eq!(resolved.id, CARVERA_Z1_MACHINE_ID);
            assert_eq!(resolved.name, "Makera Z1");
            assert!(resolved.is_builtin);
        }

        // Explicit custom user machine with id = "makera-z1" is NEVER shadowed by the alias
        let custom = clone_machine_definition(&z1, "makera-z1", "My Custom Makera Z1").unwrap();
        save_user_machine_in(&custom, &user_dir).unwrap();

        let resolved_custom =
            resolve_machine_definition_in("makera-z1", Some(&user_dir), None).unwrap();
        assert_eq!(resolved_custom.id, "makera-z1");
        assert_eq!(resolved_custom.name, "My Custom Makera Z1");
        assert!(!resolved_custom.is_builtin);

        // Canonical `"carvera-z1"` still resolves the read-only built-in
        let resolved_builtin =
            resolve_machine_definition_in(CARVERA_Z1_MACHINE_ID, Some(&user_dir), None).unwrap();
        assert_eq!(resolved_builtin.id, CARVERA_Z1_MACHINE_ID);
        assert_eq!(resolved_builtin.name, "Makera Z1");
        assert!(resolved_builtin.is_builtin);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn machine_definition_limit_checks_report_structured_violations() {
        use chip_math::{Aabb3, DVec3};

        let mut compact = builtin_generic_machine();
        compact.name = "Compact Mill".to_string();
        compact.travel_mm.x_mm = 100.0;
        compact.travel_mm.y_mm = 100.0;
        compact.travel_mm.z_mm = 50.0;
        compact.spindle.min_rpm = 2_000.0;
        compact.spindle.max_rpm = 12_000.0;
        compact.kinematics.max_cut_feed_xy_mm_min = 1_500.0;
        compact.kinematics.max_cut_feed_z_mm_min = 400.0;
        compact.rotary = None;

        let ok_box = Aabb3 {
            min: DVec3::ZERO,
            max: DVec3::new(80.0, 80.0, 30.0),
        };
        assert!(compact.check_travel_bounds_mm(&ok_box).is_empty());

        let big_box = Aabb3 {
            min: DVec3::ZERO,
            max: DVec3::new(140.0, 80.0, 30.0),
        };
        let travel_v = compact.check_travel_bounds_mm(&big_box);
        assert_eq!(travel_v.len(), 1);
        assert_eq!(travel_v[0].kind, MachineLimitViolationKind::TravelExceeded);
        assert!(travel_v[0].message.contains("travel envelope"));

        assert!(compact.check_spindle_rpm(8_000.0).is_none());
        let rpm_hi = compact.check_spindle_rpm(18_000.0).unwrap();
        assert_eq!(rpm_hi.kind, MachineLimitViolationKind::SpindleRpmOutOfRange);
        assert!(rpm_hi.message.contains("spindle range"));
        let rpm_lo = compact.check_spindle_rpm(1_000.0).unwrap();
        assert_eq!(rpm_lo.kind, MachineLimitViolationKind::SpindleRpmOutOfRange);

        assert!(compact.check_feed_rate_mm_min(1_200.0).is_none());
        let feed_xy = compact.check_feed_rate_mm_min(2_500.0).unwrap();
        assert_eq!(feed_xy.kind, MachineLimitViolationKind::FeedXyExceeded);
        assert!(feed_xy.message.contains("XY limit"));

        assert!(compact.check_plunge_feed_rate_mm_min(300.0).is_none());
        let feed_z = compact.check_plunge_feed_rate_mm_min(600.0).unwrap();
        assert_eq!(feed_z.kind, MachineLimitViolationKind::FeedZExceeded);
        assert!(feed_z.message.contains("Z limit"));

        assert!(compact.check_rotary_capability(None).is_none());
        let rot = compact.check_rotary_capability(Some('A')).unwrap();
        assert_eq!(rot.kind, MachineLimitViolationKind::RotaryUnsupported);
        assert!(rot.message.contains("3-axis only"));

        let carvera = builtin_carvera_air_machine();
        assert!(carvera.check_rotary_capability(Some('A')).is_none());
        let cap = carvera
            .check_rotary_stock_capacity_mm('A', 500.0, 80.0)
            .unwrap();
        assert_eq!(cap.kind, MachineLimitViolationKind::RotaryCapacityExceeded);
    }
}
