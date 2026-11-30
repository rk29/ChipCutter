#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{
    MachiningBoundaryConfig, MachiningBoundaryMode, Operation, OperationKind, ToolContainmentMode,
};
use chip_math::{EvalContext, ParamLength};

#[test]
fn operation_machining_boundary_accessors_cover_facing_and_all_7_3d_strategies() {
    for kind in OperationKind::ALL {
        let mut op = Operation::new("op_test", kind.default_name(), kind);
        let expected_some = matches!(
            kind,
            OperationKind::Facing
                | OperationKind::Waterline3D
                | OperationKind::Adaptive3D
                | OperationKind::Parallel3D
                | OperationKind::Scallop3D
                | OperationKind::Pencil3D
                | OperationKind::Undercut3D
                | OperationKind::Deburr3D
        );
        assert_eq!(
            op.machining_boundary().is_some(),
            expected_some,
            "unexpected machining_boundary() presence for {kind:?}"
        );
        if expected_some {
            let b = op.machining_boundary_mut().unwrap();
            b.boundary_mode = MachiningBoundaryMode::SelectedRegions;
            b.tool_containment = ToolContainmentMode::ToolInsideBoundary;
            b.boundary_offset = ParamLength::from_mm(-1.25);
            let read_back = op.machining_boundary().unwrap();
            assert_eq!(
                *read_back,
                MachiningBoundaryConfig::new(
                    MachiningBoundaryMode::SelectedRegions,
                    ToolContainmentMode::ToolInsideBoundary,
                    -1.25
                )
            );
        }
    }

    // Verify Adaptive3DParams default preserves StockBox + ToolOutsideBoundary + 1.0 mm offset
    let op_a3d = Operation::new("op_a", "Adaptive3D", OperationKind::Adaptive3D);
    assert_eq!(
        *op_a3d.machining_boundary().unwrap(),
        MachiningBoundaryConfig::new(
            MachiningBoundaryMode::StockBox,
            ToolContainmentMode::ToolOutsideBoundary,
            1.0
        )
    );
}

#[test]
fn model_bounding_box_per_side_offset_formulas_reevaluate_all_four_fields() {
    let mut eval_ctx = EvalContext::default();
    eval_ctx.set_var("tool_r", 2.0);
    let mut cfg = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelBoundingBox,
        ToolContainmentMode::ToolOutsideBoundary,
        1.0,
    );
    cfg.model_bounds_offset_x_neg = ParamLength::parse("tool_r + 0.5", &eval_ctx).unwrap();
    cfg.model_bounds_offset_x_pos = ParamLength::parse("-tool_r - 1.0", &eval_ctx).unwrap();
    cfg.model_bounds_offset_y_neg = ParamLength::parse("tool_r * 0.5", &eval_ctx).unwrap();
    cfg.model_bounds_offset_y_pos = ParamLength::parse("-tool_r", &eval_ctx).unwrap();

    eval_ctx.set_var("tool_r", 3.0);
    cfg.reevaluate(&eval_ctx);
    assert!((cfg.model_bounds_offset_x_neg.value_mm - 3.5).abs() < 1e-9);
    assert!((cfg.model_bounds_offset_x_pos.value_mm - (-4.0)).abs() < 1e-9);
    assert!((cfg.model_bounds_offset_y_neg.value_mm - 1.5).abs() < 1e-9);
    assert!((cfg.model_bounds_offset_y_pos.value_mm - (-3.0)).abs() < 1e-9);
}
