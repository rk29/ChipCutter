//! Comprehensive MCP D7 unit tests (`project_set_properties`, `project_swap_machine`,
//! `tools_manage`) covering every audited bug fix, Rest + carryover dirty propagation,
//! V-Carve clearing-tool protection, deterministic sorting, and atomic Undo invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{
    Contour2DParams, GeometrySelectionItem, Operation, OperationKind, OperationStatus,
    RestMachiningMode, RotaryDriveMode, Setup, StrategyParams, VCarveParams, WorkOffsetSlot,
};
use chip_machines::builtin_carvera_machine;
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{ProjectDocument, ProjectSession, ToolpathCache};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, CuttingPreset, Tool, ToolId, default_starter_tool_library};
use serde_json::{Value, json};

use super::{LoadedCadAssets, McpSessionContext, McpSessionExecutor};
use crate::protocol::ContentBlock;

fn exec_tool(
    session: &mut ProjectSession,
    assets: &mut LoadedCadAssets,
    ctx: &mut McpSessionContext,
    name: &str,
    args: Value,
) -> (Value, bool) {
    let mut cache = ToolpathCache::new(64);
    let mut guard = None;
    let res = McpSessionExecutor::execute_tool_in_session(
        session, assets, &mut cache, ctx, &mut guard, name, args,
    )
    .expect("protocol-level MCP call should succeed");
    let text = match res.content.first() {
        Some(ContentBlock::Text { text }) => text.clone(),
        _ => String::new(),
    };
    let parsed = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
    (parsed, res.is_error)
}

fn make_flat_tool(id: &str, num: u32, dia: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: num,
        length_offset_number: num,
        diameter_offset_number: num,
        name: format!("T{num} {dia}mm Flat"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: dia,
            flute_length_mm: 18.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: dia,
            flutes: 3,
        },
        stickout_length_mm: 25.0,
        spindle_direction: chip_tools::SpindleDirection::Cw,
        default_coolant: chip_tools::CoolantMode::Flood,
        presets: vec![CuttingPreset {
            id: format!("p_{id}_alu"),
            name: "Aluminum".to_string(),
            material: "Aluminum 6061-T6".to_string(),
            material_id: Some("aluminum-6061-t6".to_string()),
            spindle_rpm: 16_000.0,
            surface_speed_m_min: 300.0,
            cutting_feed_mm_min: 1200.0,
            chipload_mm_tooth: 0.025,
            lead_feed_mm_min: 960.0,
            ramp_feed_mm_min: 600.0,
            plunge_feed_mm_min: 350.0,
            default_stepdown_mm: 2.0,
            default_stepover_mm: dia * 0.4,
            optimal_load_mm: Some(dia * 0.2),
            coolant_override: None,
        }],
    }
}

fn make_vbit_tool(id: &str, num: u32) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: num,
        length_offset_number: num,
        diameter_offset_number: num,
        name: format!("T{num} 90deg V-Bit"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        geometry: CutterGeometry::ChamferMill {
            diameter_mm: 12.0,
            tip_diameter_mm: 0.2,
            included_angle_deg: 90.0,
            flute_length_mm: 8.0,
            overall_length_mm: 45.0,
            shank_diameter_mm: 6.0,
            flutes: 2,
        },
        stickout_length_mm: 20.0,
        spindle_direction: chip_tools::SpindleDirection::Cw,
        default_coolant: chip_tools::CoolantMode::Disabled,
        presets: vec![CuttingPreset {
            id: format!("p_{id}_wood"),
            name: "Hardwood".to_string(),
            material: "Hardwood".to_string(),
            material_id: Some("hardwood".to_string()),
            spindle_rpm: 18_000.0,
            surface_speed_m_min: 200.0,
            cutting_feed_mm_min: 1500.0,
            chipload_mm_tooth: 0.04,
            lead_feed_mm_min: 1200.0,
            ramp_feed_mm_min: 750.0,
            plunge_feed_mm_min: 400.0,
            default_stepdown_mm: 2.0,
            default_stepover_mm: 1.5,
            optimal_load_mm: None,
            coolant_override: None,
        }],
    }
}

fn make_two_setup_vcarve_and_rest_project() -> ProjectDocument {
    let mut doc = ProjectDocument::new("D7 Parity Project");
    let t_primary = make_flat_tool("tool_primary", 1, 6.0);
    let t_rest = make_flat_tool("tool_rest", 2, 3.0);
    let t_vbit = make_vbit_tool("tool_vbit", 3);
    let t_clear = make_flat_tool("tool_clear", 4, 4.0);
    let t_unused = make_flat_tool("tool_unused", 5, 8.0);
    doc.tools = vec![t_primary, t_rest, t_vbit, t_clear, t_unused];
    let mut doc = ProjectSession::from_sample(doc, None, false).into_document();

    // Op 1: Primary contour with tool_primary
    let mut op1 = Operation::new("op_1", "Contour Primary", OperationKind::Contour2D);
    op1.tool_id = Some(ToolId("tool_primary".to_string()));
    op1.preset_id = Some("p_tool_primary_alu".to_string());
    op1.strategy = Some(StrategyParams::Contour2D(Contour2DParams::default()));
    op1.runtime_status = OperationStatus::Clean;

    // Op 2: Downstream Rest Machining referencing preceding ops (uses tool_rest)
    let mut op2 = Operation::new("op_2", "Rest Followup", OperationKind::Pocket2D);
    op2.tool_id = Some(ToolId("tool_rest".to_string()));
    op2.preset_id = Some("p_tool_rest_alu".to_string());
    op2.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op2.runtime_status = OperationStatus::Clean;

    // Op 3: V-Carve using tool_vbit primary AND tool_clear as clearing_tool_id
    let mut op3 = Operation::new("op_3", "VCarve Clearing", OperationKind::VCarve);
    op3.tool_id = Some(ToolId("tool_vbit".to_string()));
    op3.preset_id = Some("p_tool_vbit_wood".to_string());
    op3.strategy = Some(StrategyParams::VCarve(VCarveParams {
        clearing_tool_id: Some(ToolId("tool_clear".to_string())),
        clearing_preset_id: Some("p_tool_clear_alu".to_string()),
        ..VCarveParams::default()
    }));
    op3.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations = vec![op1, op2, op3];

    // Setup 2: Carryover downstream of Setup 1
    let mut s2 = Setup::new("setup_2", "Setup 2 Carryover", WorkOffsetSlot::G55);
    s2.carryover_from_setup_id = Some(doc.setups[0].id.clone());
    let mut op4 = Operation::new("op_4", "Carryover Op", OperationKind::Contour2D);
    op4.tool_id = Some(ToolId("tool_rest".to_string()));
    op4.strategy = Some(StrategyParams::Contour2D(Contour2DParams::default()));
    op4.runtime_status = OperationStatus::Clean;
    s2.operations = vec![op4];
    doc.setups.push(s2);

    doc
}

#[test]
fn project_set_properties_rejects_blank_name_preserves_rotary_post_and_reevaluates_sketch_units() {
    let mut doc = ProjectDocument::new("Original Job");
    for t in default_starter_tool_library().tools {
        doc.ensure_tool_embedded(&t);
    }

    // Setup 0: 3-axis; Setup 1: 4-axis rotary with custom rotary post + distinct chuck size
    doc.setups[0].post_profile = "grbl".to_string();
    let mut s_rot = Setup::new("setup_rotary", "Rotary Setup", WorkOffsetSlot::G55);
    s_rot.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    s_rot.post_profile = "grbl-4axis-a".to_string();
    s_rot.rotary.chuck_diameter = ParamLength::from_mm(42.0);
    s_rot.rotary.chuck_length = ParamLength::from_mm(35.0);
    let mut rot_op = Operation::new("op_rot", "Rotary Op", OperationKind::Facing);
    rot_op.runtime_status = OperationStatus::Clean;
    s_rot.operations.push(rot_op);
    doc.setups.push(s_rot);

    // Add a parametric sketch with unit-sensitive expression ("2") and a Clean op referencing it
    let mut sk = SketchLayer::new("sketch_1", "Unit Sketch", &doc.setups[0].id);
    sk.entities.push(SketchEntityEntry {
        id: "rect_u".to_string(),
        name: "Unit Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength {
                expr: Some("2".to_string()),
                value_mm: 2.0,
            },
            height: ParamLength::from_mm(10.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    doc.sketches.push(sk);
    let mut sk_op = Operation::new("op_sk", "Sketch Contour", OperationKind::Contour2D);
    sk_op
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sketch_1".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    sk_op.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(sk_op);

    let mut session = ProjectSession::new(doc);
    let mut assets = LoadedCadAssets::default();
    let mut ctx = McpSessionContext::default();

    // 1. Blank project name must fail cleanly with zero Undo
    let (err_val, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "project_set_properties",
        json!({ "name": "   " }),
    );
    assert!(is_err, "blank project name must fail: {err_val}");
    assert_eq!(session.doc().project_name, "Original Job");
    assert_eq!(session.undo_len(), 0);

    // 2. Switching to Carvera with sync_setups=true preserves 4-axis rotary post AND syncs chuck dims
    let carvera = builtin_carvera_machine();
    let carvera_rotary = carvera.rotary.as_ref().unwrap();
    let expected_chuck_d = carvera_rotary.chuck_diameter_mm;
    let expected_chuck_l = carvera_rotary.chuck_length_mm;
    let expected_rot_post = carvera_rotary
        .default_post_profile_4axis
        .as_deref()
        .unwrap_or("grbl-4axis-a");
    let (res, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "project_set_properties",
        json!({ "machine": "carvera", "sync_setups": true }),
    );
    assert!(!is_err, "machine switch failed: {res}");
    assert_eq!(res["setups_synced"], json!(true));
    assert_eq!(
        session.doc().setups[0].post_profile,
        carvera.default_post_profile
    );
    assert_eq!(
        session.doc().setups[1].post_profile,
        expected_rot_post,
        "4-axis rotary post profile must NOT be clobbered by 3-axis default post"
    );
    assert_ne!(
        session.doc().setups[1].post_profile,
        carvera.default_post_profile,
        "4-axis setup must remain on a 4-axis rotary post profile"
    );
    assert!(
        (session.doc().setups[1].rotary.chuck_diameter.value_mm - expected_chuck_d).abs() < 1e-6
    );
    assert!((session.doc().setups[1].rotary.chuck_length.value_mm - expected_chuck_l).abs() < 1e-6);
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(session.undo_len(), 1);

    // Undo restores previous machine, rotary chuck, and Clean state
    assert!(session.undo().is_some());
    assert!((session.doc().setups[1].rotary.chuck_diameter.value_mm - 42.0).abs() < 1e-6);
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 3. Display unit change re-evaluates parametric sketch expressions ("2" -> 50.8 mm) and dirties dependent ops
    let (res, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "project_set_properties",
        json!({ "units": "in" }),
    );
    assert!(!is_err, "units switch failed: {res}");
    assert_eq!(res["sketches_reevaluated"], json!(true));
    assert_eq!(session.doc().display_units, DisplayUnit::Inch);
    if let SketchEntity::Rectangle { width, .. } = &session.doc().sketches[0].entities[0].entity {
        assert!(
            (width.value_mm - 50.8).abs() < 1e-6,
            "expected '2' in inches to evaluate to 50.8 mm, got {}",
            width.value_mm
        );
    } else {
        panic!("expected Rectangle entity");
    }
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert!(
        res["invalidated_op_ids"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "op_sk")
    );
    // Undo restores Millimeter, 2.0 mm width, and Clean status
    assert!(session.undo().is_some());
    assert_eq!(session.doc().display_units, DisplayUnit::Millimeter);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn project_swap_machine_dry_run_is_readonly_and_apply_remaps_primary_and_clearing_tools_with_undo()
{
    let mut session = ProjectSession::new(make_two_setup_vcarve_and_rest_project());
    let mut assets = LoadedCadAssets::default();
    let mut ctx = McpSessionContext::default();

    // 1. dry_run=true must be strictly read-only with zero Undo
    let (dry, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "project_swap_machine",
        json!({ "machine": "carvera", "dry_run": true }),
    );
    assert!(!is_err, "dry_run failed: {dry}");
    assert_eq!(dry["dry_run"], json!(true));
    assert_eq!(session.undo_len(), 0);
    assert_eq!(session.doc().machine_id, None);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 2. Apply machine swap remapping BOTH primary (tool_primary) and V-Carve clearing (tool_clear),
    //    pruning tool_unused while sparing active tools, and propagating Rest + carryover dirtying
    let carvera = builtin_carvera_machine();
    let rep_id = carvera.tools[0].id.0.clone();
    let (applied, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "project_swap_machine",
        json!({
            "machine": "carvera",
            "dry_run": false,
            "sync_setups": true,
            "prune_unused": true,
            "choices": {
                "tool_primary": rep_id,
                "tool_clear": rep_id,
                "tool_rest": "keep",
                "tool_vbit": "keep"
            }
        }),
    );
    assert!(!is_err, "swap apply failed: {applied}");
    assert_eq!(session.doc().machine_id.as_deref(), Some("carvera"));
    assert_eq!(
        session.doc().setups[0].operations[0].tool_id,
        Some(ToolId(rep_id.clone()))
    );
    assert_eq!(
        session.doc().setups[0].operations[2].clearing_tool_id(),
        Some(&ToolId(rep_id.clone())),
        "V-Carve clearing_tool_id must be remapped atomically"
    );
    // Downstream Rest op and Setup 2 carryover op must be dirty
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    // tool_unused pruned; active tools kept
    assert!(
        session
            .doc()
            .tool(&ToolId("tool_unused".to_string()))
            .is_none()
    );
    assert!(
        session
            .doc()
            .tool(&ToolId("tool_vbit".to_string()))
            .is_some()
    );
    assert_eq!(session.undo_len(), 1);

    // Undo restores everything atomically
    assert!(session.undo().is_some());
    assert_eq!(session.doc().machine_id, None);
    assert_eq!(
        session.doc().setups[0].operations[0].tool_id,
        Some(ToolId("tool_primary".to_string()))
    );
    assert_eq!(
        session.doc().setups[0].operations[2].clearing_tool_id(),
        Some(&ToolId("tool_clear".to_string()))
    );
    assert!(
        session
            .doc()
            .tool(&ToolId("tool_unused".to_string()))
            .is_some()
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn tools_manage_protects_vcarve_clearing_tools_enforces_unique_sorted_ids_and_dirties_dependents() {
    let mut session = ProjectSession::new(make_two_setup_vcarve_and_rest_project());
    let mut assets = LoadedCadAssets::default();
    let mut ctx = McpSessionContext::default();

    // 1. Add tools out of tool_number order -> sorted deterministically; duplicate ID rejected
    let (res, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({ "action": "add", "tool": "custom_hi", "tool_number": 99, "diameter_mm": 6.0 }),
    );
    assert!(!is_err, "add custom_hi failed: {res}");
    let (res, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({ "action": "add", "tool": "custom_lo", "tool_number": 0, "diameter_mm": 2.0 }),
    );
    assert!(!is_err, "add custom_lo failed: {res}");
    assert_eq!(session.doc().tools[0].id.0, "custom_lo");
    assert_eq!(session.doc().tools.last().unwrap().id.0, "custom_hi");

    let undo_before_dup = session.undo_len();
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({ "action": "add", "tool": "custom_lo", "diameter_mm": 2.0 }),
    );
    assert!(is_err, "duplicate tool ID must be rejected");
    assert_eq!(session.undo_len(), undo_before_dup);

    // 2. remove without force rejects active V-Carve clearing_tool_id; prune_unused spares it!
    let undo_before_rm = session.undo_len();
    let (rm_err, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({ "action": "remove", "tool": "tool_clear" }),
    );
    assert!(
        is_err,
        "remove without force must protect active V-Carve clearing tool: {rm_err}"
    );
    assert_eq!(session.undo_len(), undo_before_rm);

    let (pruned, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({ "action": "prune_unused" }),
    );
    assert!(!is_err, "prune_unused failed: {pruned}");
    assert!(
        session
            .doc()
            .tool(&ToolId("tool_clear".to_string()))
            .is_some(),
        "prune_unused must spare active V-Carve clearing tool"
    );
    assert!(
        session
            .doc()
            .tool(&ToolId("tool_unused".to_string()))
            .is_none()
    );

    // 3. remove(force=true) detaches clearing_tool_id, dirties V-Carve + carryover, and supports Undo
    let (forced, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({ "action": "remove", "tool": "tool_clear", "force": true }),
    );
    assert!(!is_err, "forced remove failed: {forced}");
    assert!(
        session
            .doc()
            .tool(&ToolId("tool_clear".to_string()))
            .is_none()
    );
    assert_eq!(
        session.doc().setups[0].operations[2].clearing_tool_id(),
        None
    );
    assert_eq!(
        session.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert!(
        forced["detached_op_ids"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "op_3")
    );
    // Undo restores tool_clear, clearing_tool_id, and Clean status
    assert!(session.undo().is_some());
    assert!(
        session
            .doc()
            .tool(&ToolId("tool_clear".to_string()))
            .is_some()
    );
    assert_eq!(
        session.doc().setups[0].operations[2].clearing_tool_id(),
        Some(&ToolId("tool_clear".to_string()))
    );
    assert_eq!(
        session.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 4. edit dirties primary op, downstream Rest op, and Setup 2 carryover op, and Undo restores
    let (edited, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({ "action": "edit", "tool": "tool_primary", "diameter_mm": 5.5 }),
    );
    assert!(!is_err, "edit failed: {edited}");
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 5. upsert_preset & remove_preset dirty ops referencing the tool (including clearing tool!)
    let (upserted, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({
            "action": "upsert_preset",
            "tool": "tool_clear",
            "preset_id": "p_tool_clear_alu",
            "rpm": 14000.0
        }),
    );
    assert!(!is_err, "upsert_preset failed: {upserted}");
    assert_eq!(
        session.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Clean
    );

    let (removed_p, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({
            "action": "remove_preset",
            "tool": "tool_clear",
            "preset_id": "p_tool_clear_alu"
        }),
    );
    assert!(!is_err, "remove_preset failed: {removed_p}");
    assert_eq!(
        session.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Dirty
    );
    if let Some(StrategyParams::VCarve(vp)) = &session.doc().setups[0].operations[2].strategy {
        assert_eq!(vp.clearing_preset_id, None);
    }
    assert!(session.undo().is_some());

    // 6. sync_from_machine overwrites modified embedded machine tool by default (matching CLI)
    let carvera = builtin_carvera_machine();
    let sample_tid = carvera.tools[0].id.0.clone();
    let original_name = carvera.tools[0].name.clone();
    let (synced1, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({ "action": "sync_from_machine", "machine": "carvera" }),
    );
    assert!(!is_err, "initial sync_from_machine failed: {synced1}");
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({ "action": "edit", "tool": sample_tid, "name": "Locally Tweaked Name" }),
    );
    assert!(!is_err);
    assert_eq!(
        session
            .doc()
            .tool(&ToolId(sample_tid.clone()))
            .unwrap()
            .name,
        "Locally Tweaked Name"
    );

    // overwrite_existing=false preserves local edit
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({
            "action": "sync_from_machine",
            "machine": "carvera",
            "overwrite_existing": false
        }),
    );
    assert!(!is_err);
    assert_eq!(
        session
            .doc()
            .tool(&ToolId(sample_tid.clone()))
            .unwrap()
            .name,
        "Locally Tweaked Name"
    );

    // default overwrite_existing=true overwrites local edit back to machine definition
    let (synced2, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "tools_manage",
        json!({ "action": "sync_from_machine", "machine": "carvera" }),
    );
    assert!(!is_err, "overwrite sync_from_machine failed: {synced2}");
    assert_eq!(
        session.doc().tool(&ToolId(sample_tid)).unwrap().name,
        original_name
    );
    assert!(synced2["updated_count"].as_u64().unwrap() >= 1);
}

#[test]
fn tool_validate_unknown_project_machine_emits_fallback_warning_when_arg_omitted() {
    let mut doc = ProjectDocument::new("Unknown Machine Validate");
    doc.machine_id = Some("nonexistent-mill-9000".to_string());
    let mut session = ProjectSession::new(doc);
    let mut assets = LoadedCadAssets::default();
    let mut ctx = McpSessionContext::default();

    let (res, is_err) = exec_tool(&mut session, &mut assets, &mut ctx, "validate", json!({}));
    assert!(
        !is_err,
        "validate should succeed with fallback warning: {res}"
    );
    let diagnostics = res["diagnostics"]
        .as_array()
        .expect("validate result must include diagnostics array");
    assert!(
        diagnostics.iter().any(|d| {
            d["message"]
                .as_str()
                .is_some_and(|m| m.contains("unknown machine_id 'nonexistent-mill-9000'"))
        }),
        "expected unknown machine_id fallback warning when machine arg is omitted, got: {res}"
    );
}
