#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cli::run_from_args;
use chip_project::ProjectDocument;
use chip_tools::AUTO_MATERIAL_PRESET_ID;
use serde_json::Value;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn fresh_temp_dir(label: &str) -> PathBuf {
    let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_m127_{label}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn run_ok(args: &[&str]) -> String {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("chipcutter");
    full.extend_from_slice(args);
    let out = run_from_args(full);
    assert_eq!(
        out.exit_code,
        0,
        "command `chipcutter {}` failed (exit={}):\nSTDOUT:\n{}\nSTDERR:\n{}",
        args.join(" "),
        out.exit_code,
        out.stdout,
        out.stderr
    );
    out.stdout
}

fn run_json(args: &[&str]) -> Value {
    let stdout = run_ok(args);
    serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!(
            "invalid JSON from `chipcutter {}`: {e}\nRAW:\n{stdout}",
            args.join(" ")
        )
    })
}

#[test]
fn m127_tools_match_preset_quality_derive_and_add_preset_parity() {
    let dir = fresh_temp_dir("match_and_add_preset");
    let cfg_dir = dir.join("config");
    let proj_path = dir.join("m127_presets.chip.toml");
    let p = proj_path.to_str().unwrap();
    let cfg = cfg_dir.to_str().unwrap();

    // 1. `tools list-materials` alias returns all 13 built-in materials
    let mats = run_json(&["tools", "list-materials", "--json"]);
    let mat_arr = mats.as_array().expect("materials JSON array");
    assert_eq!(mat_arr.len(), 13);
    assert!(mat_arr.iter().any(|m| m["id"] == "epoxy-tooling-board"));
    assert!(mat_arr.iter().any(|m| m["id"] == "machinable-wax"));

    // Create project with an aluminum-only custom cutter
    run_json(&[
        "project",
        "new",
        p,
        "--name",
        "M127 Presets",
        "--machine",
        "milo-1.5",
        "--material",
        "aluminum-6061-t6",
        "--pure-2d",
        "--stock-x",
        "100",
        "--stock-y",
        "100",
        "--stock-z",
        "12",
        "--json",
    ]);

    run_json(&[
        "tools",
        "add",
        "--project",
        p,
        "--id",
        "t_m127_flat6",
        "--number",
        "99",
        "--name",
        "6mm 3FL Test Flat",
        "--type",
        "flat",
        "--diameter",
        "6.0",
        "--flutes",
        "3",
        "--stickout",
        "20.0",
        "--json",
    ]);

    // 2. `tools add-preset` rejects invalid `--material-id`
    let bad_mid = run_from_args([
        "chipcutter",
        "tools",
        "add-preset",
        "--project",
        p,
        "--tool",
        "t_m127_flat6",
        "--material-id",
        "unobtainium-9999",
        "--derive",
        "--json",
    ]);
    assert_ne!(bad_mid.exit_code, 0, "invalid --material-id must fail");

    // 3. `tools add-preset --material-id aluminum-6061-t6 --derive` computes physics-derived defaults
    let derived_added = run_json(&[
        "tools",
        "add-preset",
        "--project",
        p,
        "--tool",
        "t_m127_flat6",
        "--material-id",
        "aluminum-6061-t6",
        "--derive",
        "--json",
    ]);
    let preset = &derived_added["preset"];
    assert_eq!(preset["material_id"], "aluminum-6061-t6");
    assert_eq!(preset["material"], "Aluminum 6061-T6");
    assert!(preset["spindle_rpm"].as_f64().unwrap() >= 1_000.0);
    assert!(preset["cutting_feed_mm_min"].as_f64().unwrap() > 100.0);
    assert!(preset["default_stepdown_mm"].as_f64().unwrap() > 0.1);
    assert!(preset["default_stepover_mm"].as_f64().unwrap() > 0.1);
    assert!(preset["coolant_override"].is_string());

    // 4. `tools preset add --material-id brass-c360 --derive --rpm 12000 --stepdown 0.8` allows explicit overrides
    let overridden = run_json(&[
        "tools",
        "preset",
        "add",
        "--config-dir",
        cfg,
        "--project",
        p,
        "--tool",
        "t_m127_flat6",
        "--id",
        "custom_brass_ov",
        "--name",
        "Brass Tuned",
        "--material-id",
        "brass-c360",
        "--derive",
        "--rpm",
        "12000",
        "--stepdown",
        "0.8",
        "--json",
    ]);
    assert_eq!(overridden["preset"]["id"], "custom_brass_ov");
    assert_eq!(overridden["preset"]["material_id"], "brass-c360");
    assert_eq!(
        overridden["preset"]["material"],
        "Brass C360 (Free-Machining)"
    );
    assert!((overridden["preset"]["spindle_rpm"].as_f64().unwrap() - 12_000.0).abs() < 1e-6);
    assert!(
        (overridden["preset"]["default_stepdown_mm"]
            .as_f64()
            .unwrap()
            - 0.8)
            .abs()
            < 1e-6
    );

    // 5. `tools match-preset`: exact vs family_fallback vs mismatch + `--derive-if-mismatch`
    let mp_exact = run_json(&[
        "tools",
        "match-preset",
        "--project",
        p,
        "--tool",
        "t_m127_flat6",
        "--material",
        "aluminum-6061-t6",
        "--derive-if-mismatch",
        "--json",
    ]);
    assert_eq!(mp_exact["quality"], "exact");
    assert!(mp_exact["score"].as_u64().unwrap() >= 500);
    assert_eq!(mp_exact["material_id"], "aluminum-6061-t6");
    assert!(mp_exact["matched_preset"].is_object());
    assert!(
        mp_exact.get("derived_preset").is_none(),
        "exact match must not synthesize derived_preset"
    );

    let mp_family = run_json(&[
        "tools",
        "match-preset",
        "--project",
        p,
        "--tool",
        "t_m127_flat6",
        "--material",
        "aluminum-7075-t6",
        "--derive-if-mismatch",
        "--json",
    ]);
    assert_eq!(mp_family["quality"], "family_fallback");
    assert!(mp_family["score"].as_u64().unwrap() > 0);
    assert_eq!(mp_family["material_id"], "aluminum-7075-t6");
    assert!(mp_family.get("derived_preset").is_none());

    let mp_mismatch = run_json(&[
        "tools",
        "match-preset",
        "--project",
        p,
        "--tool",
        "t_m127_flat6",
        "--material",
        "machinable-wax",
        "--derive-if-mismatch",
        "--json",
    ]);
    assert_eq!(mp_mismatch["quality"], "mismatch");
    assert_eq!(mp_mismatch["score"], 0);
    assert_eq!(mp_mismatch["material_id"], "machinable-wax");
    assert!(mp_mismatch["derived_preset"].is_object());
    assert_eq!(
        mp_mismatch["derived_preset"]["material_id"],
        "machinable-wax"
    );
    assert!(
        mp_mismatch["derived_preset"]["spindle_rpm"]
            .as_f64()
            .unwrap()
            >= 1_000.0
    );

    // Human-readable output includes quality, score, material_id, and Derived line
    let mp_human = run_ok(&[
        "tools",
        "match-preset",
        "--project",
        p,
        "--tool",
        "t_m127_flat6",
        "--material",
        "machinable-wax",
        "--derive-if-mismatch",
    ]);
    assert!(mp_human.contains("Quality: mismatch"));
    assert!(mp_human.contains("machinable-wax"));
    assert!(mp_human.contains("Derived:"));
}

#[test]
fn m127_global_tool_library_cross_machine_op_auto_preset_project_summary_and_advisor_fix() {
    let dir = fresh_temp_dir("global_tools_and_advisor");
    let cfg_dir = dir.join("config");
    let proj_path = dir.join("carvera_job.chip.toml");
    let p = proj_path.to_str().unwrap();
    let cfg = cfg_dir.to_str().unwrap();

    // 1. Add a custom user tool to global config dir
    run_json(&[
        "tools",
        "add",
        "--config-dir",
        cfg,
        "--id",
        "user_shop_flat_4mm",
        "--number",
        "77",
        "--name",
        "Shop 4mm 2FL Flat",
        "--type",
        "flat",
        "--diameter",
        "4.0",
        "--flutes",
        "2",
        "--stickout",
        "18.0",
        "--json",
    ]);
    run_json(&[
        "tools",
        "add-preset",
        "--config-dir",
        cfg,
        "--tool",
        "user_shop_flat_4mm",
        "--id",
        "shop_al6061",
        "--material-id",
        "aluminum-6061-t6",
        "--derive",
        "--json",
    ]);

    // 2. `tools list --machine carvera` returns unified global catalog (user + Milo + Carvera),
    //    tagging only Carvera tools as `preferred: true`
    let global_list = run_json(&[
        "tools",
        "list",
        "--machine",
        "carvera",
        "--config-dir",
        cfg,
        "--json",
    ]);
    let all_tools = global_list["tools"].as_array().expect("tools array");
    assert_eq!(global_list["active_machine"], "carvera");
    assert!(
        all_tools.iter().any(|t| t["id"] == "user_shop_flat_4mm"
            && t["origin"] == "user"
            && t["preferred"] == false),
        "global list must include user tool marked origin=user, preferred=false"
    );
    assert!(
        all_tools
            .iter()
            .any(|t| t["id"] == "milo_t1_6mm_12loc_1fl_dlc" && t["preferred"] == false),
        "global list under Carvera must include Milo built-in tool with preferred=false"
    );
    assert!(
        global_list["preferred_count"].as_u64().unwrap() > 0,
        "Carvera must have preferred tools tagged"
    );
    assert!(
        all_tools.len() > global_list["preferred_count"].as_u64().unwrap() as usize,
        "global list must include non-preferred tools from other machines and user library"
    );

    let pref_only = run_json(&[
        "tools",
        "list",
        "--machine",
        "carvera",
        "--preferred-only",
        "--config-dir",
        cfg,
        "--json",
    ]);
    assert_eq!(pref_only["count"], global_list["preferred_count"]);

    // 3. Create a Carvera project in Aluminum 6061-T6 and assign a Milo built-in tool via `op add --tool`
    run_json(&[
        "project",
        "new",
        p,
        "--name",
        "Carvera Cross-Machine Job",
        "--machine",
        "carvera",
        "--material",
        "aluminum-6061-t6",
        "--pure-2d",
        "--stock-x",
        "100",
        "--stock-y",
        "100",
        "--stock-z",
        "10",
        "--json",
    ]);

    let added_op = run_json(&[
        "op",
        "add",
        p,
        "--strategy",
        "pocket-2d",
        "--id",
        "op_milo_tool",
        "--tool",
        "milo_t1_6mm_12loc_1fl_dlc",
        "--config-dir",
        cfg,
        "--json",
    ]);
    assert_eq!(
        added_op["operation"]["tool_id"],
        "milo_t1_6mm_12loc_1fl_dlc"
    );

    // 4. Switch op tool to the global user tool via `op set-tool` alias and then test `op set --preset auto`
    let swapped_op = run_json(&[
        "op",
        "set-tool",
        p,
        "--op",
        "op_milo_tool",
        "--tool",
        "user_shop_flat_4mm",
        "--config-dir",
        cfg,
        "--json",
    ]);
    assert_eq!(swapped_op["operation"]["tool_id"], "user_shop_flat_4mm");
    assert_eq!(swapped_op["operation"]["preset_id"], "shop_al6061");

    let auto_op = run_json(&[
        "op",
        "set",
        p,
        "--op",
        "op_milo_tool",
        "--preset",
        "AUTO",
        "--json",
    ]);
    assert_eq!(auto_op["operation"]["preset_id"], AUTO_MATERIAL_PRESET_ID);

    // 5. Switch preset back to `shop_al6061` and change project material to `machinable-wax` (WITHOUT `--apply-presets`)
    //    -> `project info` reports 1 mismatched op, and `advisor check` reports `preset_material_mismatch`!
    run_json(&[
        "op",
        "set",
        p,
        "--op",
        "op_milo_tool",
        "--preset",
        "shop_al6061",
        "--json",
    ]);
    let set_wax = run_json(&[
        "project",
        "set-properties",
        p,
        "--material",
        "machinable-wax",
        "--json",
    ]);
    assert_eq!(set_wax["preset_match_summary"]["ops_with_tools"], 1);
    assert_eq!(set_wax["preset_match_summary"]["mismatched_count"], 1);
    assert_eq!(set_wax["preset_match_summary"]["needing_update_count"], 1);

    let info_before = run_json(&["project", "info", p, "--json"]);
    assert_eq!(info_before["preset_match_summary"]["mismatched_count"], 1);

    let info_human = run_ok(&["project", "info", p]);
    assert!(info_human.contains("1 mismatched"));

    // 6. `advisor check` emits `preset_material_mismatch` warning + `set_preset_id` fix, and `advisor fix --all` resolves it!
    let adv_before = run_json(&["advisor", "check", p, "--json"]);
    let findings = adv_before["setups"][0]["operations"][0]["findings"]
        .as_array()
        .expect("findings array");
    let mismatch_finding = findings
        .iter()
        .find(|f| f["kind"] == "preset_material_mismatch")
        .expect("advisor check must flag preset_material_mismatch");
    assert_eq!(mismatch_finding["severity"], "warning");
    assert_eq!(mismatch_finding["suggested_fix"]["kind"], "set_preset_id");
    assert_eq!(
        mismatch_finding["suggested_fix"]["preset_id"],
        AUTO_MATERIAL_PRESET_ID
    );

    let adv_fix = run_json(&["advisor", "fix", p, "--all", "--json"]);
    assert!(adv_fix["applied_count"].as_u64().unwrap() >= 1);
    let after_findings = adv_fix["after_report"]["setups"][0]["operations"][0]
        .get("findings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !after_findings
            .iter()
            .any(|f| f["kind"] == "preset_material_mismatch"),
        "advisor fix --all must clear preset_material_mismatch"
    );

    let reloaded = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(
        reloaded.setups[0].operations[0].preset_id.as_deref(),
        Some(AUTO_MATERIAL_PRESET_ID)
    );

    // 7. Reset preset to `shop_al6061` and verify `project set-properties --apply-presets` upgrades to auto & clears mismatch summary
    run_json(&[
        "op",
        "set",
        p,
        "--op",
        "op_milo_tool",
        "--preset",
        "shop_al6061",
        "--json",
    ]);
    let applied = run_json(&[
        "project",
        "set-properties",
        p,
        "--material",
        "machinable-wax",
        "--apply-presets",
        "--json",
    ]);
    assert_eq!(applied["presets_updated"], 1);
    assert_eq!(applied["preset_match_summary"]["exact_or_auto_count"], 1);
    assert_eq!(applied["preset_match_summary"]["mismatched_count"], 0);
    assert_eq!(applied["preset_match_summary"]["needing_update_count"], 0);
}
