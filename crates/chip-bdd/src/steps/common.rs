//! Shared world/driver/toolpath helpers and re-exports of canonical builders from
//! [`crate::builders`] reused across ChipCutter BDD step modules.

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel};
use chip_cam::{FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem, StockConfig};
#[cfg(test)]
use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D, ToolpathSegment3D};
#[cfg(test)]
use chip_math::{Aabb2, DVec2};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, ParamLength};
use chip_project::{ProjectDocument, ToolpathCache};

pub use crate::builders::{
    geometry::{box_stl_bytes, build_stored_zip_bytes, make_rect_sketch},
    project::make_single_setup_project,
    tools::{ball_endmill, flat_endmill, twist_drill},
};
use crate::{
    driver::{DriverGenerateOutcome, DriverGenerateRequest, DriverGenerateSummary},
    registry::StepError,
    world::BddWorld,
};

// ── Step Assertion & Missing-State Macros ────────────────────────────────────────────────────────

/// Returns `Err(StepError::Assertion(...))` when `$cond` is `false`.
macro_rules! ensure_step {
    ($cond:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {{
        let cond: bool = $cond;
        if !cond {
            return Err($crate::registry::StepError::Assertion(format!($fmt $(, $arg)*)));
        }
    }};
    ($cond:expr, $msg:expr $(,)?) => {{
        let cond: bool = $cond;
        if !cond {
            return Err($crate::registry::StepError::Assertion(
                ::std::string::ToString::to_string(&$msg),
            ));
        }
    }};
}

/// Returns `Err(StepError::Assertion(...))` when `(actual - expected).abs() > tol` (or NaN).
macro_rules! ensure_approx_eq {
    ($actual:expr, $expected:expr, $tol:expr, $($arg:tt)+) => {{
        let actual = $actual;
        let expected = $expected;
        let tol = $tol;
        let delta = (actual - expected).abs();
        let within_tol: bool = delta <= tol;
        if !within_tol {
            return Err($crate::registry::StepError::Assertion(format!(
                "{}: actual={actual:.6}, expected={expected:.6}, delta={delta:.6} (tol={tol:.6})",
                format_args!($($arg)+),
            )));
        }
    }};
}

/// Unwraps an `Option<T>` or returns `Err(StepError::MissingState(...))`.
macro_rules! require_state {
    ($opt:expr $(,)?) => {
        match $opt {
            Some(v) => v,
            None => {
                return Err($crate::registry::StepError::MissingState(
                    ::std::string::String::from(stringify!($opt)),
                ));
            }
        }
    };
    ($opt:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        match $opt {
            Some(v) => v,
            None => {
                return Err($crate::registry::StepError::MissingState(format!($fmt $(, $arg)*)));
            }
        }
    };
    ($opt:expr, $msg:expr $(,)?) => {
        match $opt {
            Some(v) => v,
            None => {
                return Err($crate::registry::StepError::MissingState(
                    ::std::string::ToString::to_string(&$msg),
                ));
            }
        }
    };
}

/// Unwraps an `Option<T>` or returns `Err(StepError::Assertion(...))`.
macro_rules! require_step {
    ($opt:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        match $opt {
            Some(v) => v,
            None => {
                return Err($crate::registry::StepError::Assertion(format!($fmt $(, $arg)*)));
            }
        }
    };
    ($opt:expr, $msg:expr $(,)?) => {
        match $opt {
            Some(v) => v,
            None => {
                return Err($crate::registry::StepError::Assertion(
                    ::std::string::ToString::to_string(&$msg),
                ));
            }
        }
    };
}

/// Unwraps a `Result<T, E>` or returns `Err(StepError::Assertion("<context>: {err}"))`.
macro_rules! require_ok {
    ($res:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        match $res {
            Ok(v) => v,
            Err(err) => {
                return Err($crate::registry::StepError::Assertion(format!(
                    "{}: {err}",
                    format_args!($fmt $(, $arg)*),
                )));
            }
        }
    };
}

/// Unwraps an `Option<T>` or returns `Err(StepError::Execution(...))`.
macro_rules! require_exec {
    ($opt:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        match $opt {
            Some(v) => v,
            None => {
                return Err($crate::registry::StepError::Execution(format!($fmt $(, $arg)*)));
            }
        }
    };
    ($opt:expr, $msg:expr $(,)?) => {
        match $opt {
            Some(v) => v,
            None => {
                return Err($crate::registry::StepError::Execution(
                    ::std::string::ToString::to_string(&$msg),
                ));
            }
        }
    };
}

/// Unwraps a `Result<T, E>` or returns `Err(StepError::Execution("<context>: {err}"))`.
macro_rules! require_exec_ok {
    ($res:expr, $fmt:literal $(, $arg:expr)* $(,)?) => {
        match $res {
            Ok(v) => v,
            Err(err) => {
                return Err($crate::registry::StepError::Execution(format!(
                    "{}: {err}",
                    format_args!($fmt $(, $arg)*),
                )));
            }
        }
    };
}

// ── Step Handler & Capture Verifier Macros ───────────────────────────────────────────────────────

/// Generates a non-capturing `StepHandler` closure that extracts an `Option<T>` slot from
/// [`crate::world::BddWorld`] and passes a reference to `$verifier` (optionally recording a
/// trace observation first) or evaluates an inline closure body.
///
/// Always pass the resulting expression directly to `reg.then("...", then_slot!(...))` so
/// `StepRegistry`'s `#[track_caller]` records the exact registration line in `source_file`/`source_line`.
macro_rules! then_slot {
    ($($field:ident).+ => $verifier:path) => {
        |world: &mut $crate::world::BddWorld| -> ::std::result::Result<(), $crate::registry::StepError> {
            let cap = require_state!(world.$($field).+.as_ref());
            $verifier(cap)
        }
    };
    ($($field:ident).+, $label:literal => $verifier:path) => {
        |world: &mut $crate::world::BddWorld| -> ::std::result::Result<(), $crate::registry::StepError> {
            let cap = require_state!(world.$($field).+.as_ref(), $label);
            $verifier(cap)
        }
    };
    ($($field:ident).+, $label:literal => |$cap:ident| $body:expr) => {
        |world: &mut $crate::world::BddWorld| -> ::std::result::Result<(), $crate::registry::StepError> {
            let $cap = require_state!(world.$($field).+.as_ref(), $label);
            $body
        }
    };
    ($($field:ident).+, obs: $key:literal => |$cap:ident| $val:expr, $verifier:path) => {
        |world: &mut $crate::world::BddWorld| -> ::std::result::Result<(), $crate::registry::StepError> {
            let $cap = require_state!(world.$($field).+.clone());
            world.record_observation($key, $val);
            $verifier(&$cap)
        }
    };
    ($($field:ident).+ => |$cap:ident| $body:expr) => {
        |world: &mut $crate::world::BddWorld| -> ::std::result::Result<(), $crate::registry::StepError> {
            let $cap = require_state!(world.$($field).+.as_ref());
            $body
        }
    };
    ($($field:ident).+, obs: $key:literal => |$ocap:ident| $val:expr, |$cap:ident| $body:expr) => {
        |world: &mut $crate::world::BddWorld| -> ::std::result::Result<(), $crate::registry::StepError> {
            let $ocap = require_state!(world.$($field).+.clone());
            world.record_observation($key, $val);
            let $cap = &$ocap;
            $body
        }
    };
}

/// Declares concise pure read-only `fn(...) -> Result<(), StepError>` verifier functions
/// backed by one or more `ensure_step!` checks.
macro_rules! define_capture_verifiers {
    (
        $(
            $(#[$meta:meta])*
            $vis:vis fn $name:ident($($cap:ident: $ty:ty),+ $(,)?) => $cond:expr, $fmt:literal $(, $arg:expr)* ;
        )*
    ) => {
        $(
            $(#[$meta])*
            $vis fn $name($($cap: $ty),+) -> ::std::result::Result<(), $crate::registry::StepError> {
                ensure_step!($cond, $fmt $(, $arg)*);
                Ok(())
            }
        )*
    };
}

/// Declares concise multi-check pure read-only `fn(...) -> Result<(), StepError>` verifiers.
macro_rules! define_multi_verifiers {
    (
        $(
            $(#[$meta:meta])*
            $vis:vis fn $name:ident($($cap:ident: $ty:ty),+ $(,)?) {
                $( $cond:expr => $fmt:literal $(, $arg:expr)* ; )+
            }
        )*
    ) => {
        $(
            $(#[$meta])*
            $vis fn $name($($cap: $ty),+) -> ::std::result::Result<(), $crate::registry::StepError> {
                $( ensure_step!($cond, $fmt $(, $arg)*); )+
                Ok(())
            }
        )*
    };
}

/// Declares composite `fn(...) -> Result<(), StepError>` verifiers that sequence
/// multiple existing single-responsibility verifiers.
macro_rules! define_composite_verifiers {
    () => {};
    (
        $(#[$meta:meta])*
        $vis:vis fn $name:ident($cap:ident: $ty:ty $(,)?) => [$($sub:path),+ $(,)?];
        $($rest:tt)*
    ) => {
        $(#[$meta])*
        $vis fn $name($cap: $ty) -> ::std::result::Result<(), $crate::registry::StepError> {
            $( $sub($cap)?; )+
            Ok(())
        }
        define_composite_verifiers! { $($rest)* }
    };
    (
        $(#[$meta:meta])*
        $vis:vis fn $name:ident($cap1:ident: $ty1:ty, $cap2:ident: $ty2:ty $(,)?) => [$($sub:path),+ $(,)?];
        $($rest:tt)*
    ) => {
        $(#[$meta])*
        $vis fn $name($cap1: $ty1, $cap2: $ty2) -> ::std::result::Result<(), $crate::registry::StepError> {
            $( $sub($cap1, $cap2)?; )+
            Ok(())
        }
        define_composite_verifiers! { $($rest)* }
    };
    (
        $(#[$meta:meta])*
        $vis:vis fn $name:ident($cap1:ident: $ty1:ty, $cap2:ident: $ty2:ty, $cap3:ident: $ty3:ty $(,)?) => [$($sub:path),+ $(,)?];
        $($rest:tt)*
    ) => {
        $(#[$meta])*
        $vis fn $name($cap1: $ty1, $cap2: $ty2, $cap3: $ty3) -> ::std::result::Result<(), $crate::registry::StepError> {
            $( $sub($cap1, $cap2, $cap3)?; )+
            Ok(())
        }
        define_composite_verifiers! { $($rest)* }
    };
}

/// Generates a non-capturing `StepHandler` closure that requires the active project document
/// via `world.require_project()?` and invokes `$verifier(project)` or an inline body.
macro_rules! then_project {
    ($verifier:path) => {
        |world: &mut $crate::world::BddWorld| -> ::std::result::Result<(), $crate::registry::StepError> {
            $verifier(world.require_project()?)
        }
    };
    (|$proj:ident, $world:ident| $body:expr) => {
        |$world: &mut $crate::world::BddWorld| -> ::std::result::Result<(), $crate::registry::StepError> {
            let $proj = $world.require_project()?;
            $body
        }
    };
}

// ── World & Driver Helpers ───────────────────────────────────────────────────────────────────────

/// Shared user-driver toolpath generation path used by every `Given` toolpath precondition and
/// canonical `When I generate toolpaths for the setup` step.
///
/// Runs [`crate::driver::BddDriver::generate_project`] against `world`'s active project, CAD
/// document, model files, and toolpath cache, marks the driver exercised, and records the
/// structured [`DriverGenerateSummary`] on [`BddWorld::last_generate_outcome`].
pub fn run_setup_toolpath_generation(
    world: &mut BddWorld,
    setup_filter: Option<&str>,
    op_filter: Option<&str>,
) -> Result<DriverGenerateOutcome, StepError> {
    let (mut project, history) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let outcome_res = match world.cad_doc.as_ref() {
        Some(cad_doc) => {
            let model_ref = world
                .primary_model_bytes
                .as_ref()
                .map(|(n, b)| (n.as_str(), b.as_slice()));
            let extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
            world.driver.generate_project(DriverGenerateRequest {
                project: &mut project,
                cad_doc,
                cad_revision: world.cad_revision,
                cache: &mut world.toolpath_cache,
                model_bytes: model_ref,
                extra_model_files,
                setup_filter,
                op_filter,
            })
        }
        None => Err(StepError::MissingState("cad_doc".to_string())),
    };
    world.restore_project_parts(project, history);
    let outcome = outcome_res?;
    world.mark_driver_exercised();
    let summary = DriverGenerateSummary::from_outcome(&outcome);
    world.record_observation(
        "generated_toolpath_count",
        summary.generated_count.to_string(),
    );
    world.record_observation("generation_error_count", summary.error_count.to_string());
    world.last_generate_outcome = Some(summary);
    Ok(outcome)
}

/// Runs [`run_setup_toolpath_generation`] against `world`'s active project, CAD document,
/// primary model bytes, and toolpath cache, marking the driver exercised and recording
/// [`BddWorld::last_generate_outcome`].
pub fn generate_project_for_world(
    world: &mut BddWorld,
    setup_filter: Option<&str>,
    op_filter: Option<&str>,
) -> Result<DriverGenerateOutcome, StepError> {
    run_setup_toolpath_generation(world, setup_filter, op_filter)
}

/// Runs [`crate::driver::BddDriver::generate_project`] against a caller-owned project/cache
/// using `world.driver`, marking the driver exercised.
pub fn generate_for_project(
    world: &mut BddWorld,
    project: &mut ProjectDocument,
    cad_doc: &CadDocument,
    cad_revision: u64,
    cache: &mut ToolpathCache,
    model_bytes: Option<(&str, &[u8])>,
) -> Result<DriverGenerateOutcome, StepError> {
    let outcome = world.driver.generate_project(DriverGenerateRequest {
        project,
        cad_doc,
        cad_revision,
        cache,
        model_bytes,
        extra_model_files: None,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();
    Ok(outcome)
}

/// Returns the [`MotionRole`] of a toolpath segment, or `None` for rapid moves.
#[cfg(test)]
#[must_use]
pub fn seg_role(seg: &ToolpathSegment3D) -> Option<MotionRole> {
    match seg.motion {
        SegmentMotion3D::Rapid => None,
        SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => Some(role),
    }
}

/// Returns `true` when `seg` is a cutting or finish-cutting move (`Cut | FinishCut`).
#[cfg(test)]
#[must_use]
pub fn is_cut_or_finish_motion(seg: &ToolpathSegment3D) -> bool {
    matches!(seg_role(seg), Some(MotionRole::Cut | MotionRole::FinishCut))
}

/// Computes the 2D XY bounding box and minimum Z across all cutting/finishing segments
/// (`Cut | FinishCut`) of `tp`, sampling start, midpoint, and end of each segment.
#[cfg(test)]
#[must_use]
pub fn cutting_xy_aabb(tp: &GeneratedToolpath) -> Option<(Aabb2, f64)> {
    let mut aabb = Aabb2::EMPTY;
    let mut min_z = f64::INFINITY;
    let mut any = false;
    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        any = true;
        for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
            aabb.extend_point(DVec2::new(pt.x, pt.y));
            min_z = min_z.min(pt.z);
        }
    }
    any.then_some((aabb, min_z))
}

/// Computes total cutting path length (`Cut | FinishCut`) in millimeters of `tp`.
#[cfg(test)]
#[must_use]
pub fn cutting_path_length_mm(tp: &GeneratedToolpath) -> f64 {
    tp.segments_wcs
        .iter()
        .filter(|seg| is_cut_or_finish_motion(seg))
        .map(|seg| seg.length_mm())
        .sum()
}

/// Shorthand for a `GeometrySelectionItem::SketchLayerAll` referencing `sketch_id`.
#[must_use]
pub fn sketch_layer_all(sketch_id: &str) -> GeometrySelectionItem {
    GeometrySelectionItem::SketchLayerAll {
        sketch_id: sketch_id.to_string(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    }
}

/// Parses STEP bytes into a [`CadDocument`] with default tessellation chord tolerance.
pub fn load_step_doc(name: &str, step_bytes: &[u8]) -> Result<CadDocument, StepError> {
    MonstertruckKernel
        .load_step_bytes(name, step_bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load STEP '{name}': {e}")))
}

/// Builds a symmetric `StockConfig::RelativeBox` with explicit top/bottom allowances and sheet thickness.
#[must_use]
pub fn relative_box_stock_z(
    side_xy_mm: f64,
    top_z_mm: f64,
    bottom_z_mm: f64,
    sheet_z_mm: f64,
) -> StockConfig {
    StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(side_xy_mm),
        side_neg_x: ParamLength::from_mm(side_xy_mm),
        side_pos_y: ParamLength::from_mm(side_xy_mm),
        side_neg_y: ParamLength::from_mm(side_xy_mm),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_z_mm),
        bottom_offset_z: ParamLength::from_mm(bottom_z_mm),
        sheet_thickness_z: ParamLength::from_mm(sheet_z_mm),
        round_increment_mm: None,
    }
}

/// Builds a center-XY, zero-top-allowance `StockConfig::FixedBox`.
#[must_use]
pub fn fixed_box_stock(width_x_mm: f64, depth_y_mm: f64, height_z_mm: f64) -> StockConfig {
    StockConfig::FixedBox {
        width_x: ParamLength::from_mm(width_x_mm),
        depth_y: ParamLength::from_mm(depth_y_mm),
        height_z: ParamLength::from_mm(height_z_mm),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    }
}
