//! Driver-agnostic CAD model management, associative reload, and project persistence spec
//! builders shared across all 4 drivers.

use chip_project::{NewProjectSpec, NewProjectStockSpec};

/// Builds a canonical `NewProjectSpec` for a 4-axis rotary-capable machine with cylindrical stock.
#[must_use]
pub(crate) fn build_rotary_new_project_spec(
    stock_len_mm: f64,
    stock_diam_mm: f64,
) -> NewProjectSpec {
    let mut spec = NewProjectSpec::new("Rotary Parity Job");
    spec.machine_id = Some("carvera".to_string());
    spec.stock = Some(NewProjectStockSpec::FixedCylinder {
        diameter_mm: stock_diam_mm,
        length_mm: stock_len_mm,
        axis: None,
    });
    spec.enable_rotary = true;
    spec
}

/// Builds a canonical `NewProjectSpec` for a 3-axis machine with fixed-box stock.
#[must_use]
pub(crate) fn build_fixed_box_new_project_spec(
    box_x_mm: f64,
    box_y_mm: f64,
    box_z_mm: f64,
) -> NewProjectSpec {
    let mut spec = NewProjectSpec::new("Fixed Box Parity Job");
    spec.machine_id = Some("milo-1.5".to_string());
    spec.stock = Some(NewProjectStockSpec::FixedBox {
        width_x_mm: box_x_mm,
        depth_y_mm: box_y_mm,
        height_z_mm: box_z_mm,
        z_align: None,
    });
    spec
}
