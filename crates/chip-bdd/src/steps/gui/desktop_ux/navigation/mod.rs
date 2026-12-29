//! Lever C camera views/projection, mouse navigation presets, Project Browser
//! keyboard tree navigation, interactive face-pick Lay Flat & Align Edge, interactive toe-clamp /
//! cylindrical keep-out placement, and interactive 2D sketch primitive drawing.

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    // Standard camera views vs single projection toggles
    reg.given(
        "the 3D viewport is in Perspective projection mode",
        given_viewport_in_perspective_mode,
    );
    reg.given(
        "the 3D viewport is in Orthographic projection mode",
        given_viewport_in_orthographic_mode,
    );
    reg.when(
        "I cycle through standard camera views in the 3D viewport",
        when_cycle_standard_camera_views,
    );
    reg.when(
        "I toggle the 3D viewport projection mode pill",
        when_toggle_viewport_projection_pill,
    );
    reg.then(
        "each standard camera view aligns forward, right, and up vectors within tolerance",
        then_verify_standard_camera_views_only,
    );
    reg.then(
        "the 3D viewport projection mode is Orthographic",
        then_verify_projection_is_orthographic,
    );
    reg.then(
        "the 3D viewport projection mode is Perspective",
        then_verify_projection_is_perspective,
    );
    reg.then(
        "camera projection parameters remain finite and positive",
        then_verify_projection_params_finite,
    );

    // Mouse navigation preset outline
    reg.when_param(
        "I orbit, pan, and zoom the 3D viewport using the {preset:MouseNavPresetParam} mouse navigation preset",
        when_exercise_single_mouse_navigation_preset,
    );
    reg.then_param(
        "the {preset:MouseNavPresetParam} mouse navigation preset produces non-zero orbit, pan, and zoom camera deltas",
        then_verify_single_mouse_navigation_preset,
    );

    // Project Browser tree keyboard navigation (focus, collapse, expand, rename, delete)
    reg.given(
        "the setup row is focused in the Project Browser",
        given_setup_row_focused_in_browser,
    );
    reg.given(
        "the setup row is collapsed in the Project Browser",
        given_setup_row_collapsed_in_browser,
    );
    reg.when(
        "I navigate Project Browser rows using Down and Up arrow keys",
        when_navigate_browser_down_up,
    );
    reg.when(
        "I press Left arrow in the Project Browser",
        when_press_left_arrow_in_browser,
    );
    reg.when(
        "I press Right arrow in the Project Browser",
        when_press_right_arrow_in_browser,
    );
    reg.when(
        "I rename the focused row in the Project Browser using the keyboard shortcut",
        when_exercise_browser_tree_keyboard_nav,
    );
    reg.when(
        "I delete the focused row in the Project Browser using the keyboard shortcut",
        when_exercise_browser_tree_keyboard_nav,
    );
    reg.then(
        "arrow key focus navigation succeeds across 10 audited frames",
        then_verify_browser_kbd_focus_nav,
    );
    reg.then(
        "child operation rows are hidden in the Project Browser",
        then_verify_browser_child_ops_hidden,
    );
    reg.then(
        "child operation rows are visible in the Project Browser",
        then_verify_browser_child_ops_visible,
    );
    reg.then(
        "the Project Browser keyboard rename shortcut updates the selected item name",
        then_verify_browser_kbd_rename_only,
    );
    reg.then(
        "the Project Browser keyboard delete shortcut decrements the item count by 1",
        then_verify_browser_kbd_delete_only,
    );

    // Interactive face-pick Lay Flat vs Align Edge
    reg.given(
        "the workspace contains an imported 3D solid model with planar faces and straight edges",
        given_workspace_with_solid_step_model_and_setup,
    );
    reg.when(
        "I pick a part face to lay flat in the 3D viewport",
        when_pick_lay_flat_face_and_align_edge,
    );
    reg.when(
        "I pick a part edge to align in the 3D viewport",
        when_pick_lay_flat_face_and_align_edge,
    );
    reg.then(
        "the setup orientation aligns the picked face normal with positive Z",
        then_verify_lay_flat_only,
    );
    reg.then(
        "the setup orientation aligns the picked edge along the target axis",
        then_verify_align_edge_axis,
    );
    reg.then(
        "the setup orientation preserves the Z axis",
        then_verify_align_edge_preserves_z,
    );

    // Interactive toe-clamp vs cylindrical keep-out placement
    reg.when(
        "I place a toe clamp interactively in the 3D viewport",
        when_place_toe_clamp_and_cylinder_keepout_in_viewport,
    );
    reg.when(
        "I place a cylindrical keep-out region interactively in the 3D viewport",
        when_place_toe_clamp_and_cylinder_keepout_in_viewport,
    );
    reg.then(
        "the active setup contains the placed toe clamp at the clicked XY coordinates",
        then_verify_toe_clamp_only,
    );
    reg.then(
        "the active setup contains the placed cylindrical keep-out region at the clicked XY coordinates",
        then_verify_cylinder_keepout_only,
    );

    // Interactive 2D sketch drawing outline (5 shapes)
    reg.when_param(
        "I draw a {shape:InteractiveSketchShapeParam} interactively in the 2D sketch editor",
        when_draw_single_sketch_shape_interactively,
    );
    reg.then_param(
        "the active 2D sketch stores the drawn {shape:InteractiveSketchShapeParam} entity with closed geometry and zero exotic glyphs",
        then_verify_single_interactive_sketch_shape,
    );
}

mod browser_keyboard;
mod camera_and_mouse;
mod viewport_interactions;

use browser_keyboard::*;
use camera_and_mouse::*;
use viewport_interactions::*;

#[cfg(test)]
pub use browser_keyboard::verify_browser_kbd_nav_capture;
#[cfg(test)]
pub use camera_and_mouse::{verify_camera_views_projection_capture, verify_mouse_presets_capture};
#[cfg(test)]
pub use viewport_interactions::{
    verify_face_edge_orient_capture, verify_fixture_interactive_place_capture,
    verify_interactive_sketch_draw_capture,
};
