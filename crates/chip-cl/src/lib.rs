//! Typed Cutter Location (CL) IR events, toolpath spans, and work-offset / rotary-unwind
//! primitives shared between `chip-cam`, `chip-sim`, and `chip-post` (`chip-cl`).

pub mod cl_data;
pub mod header_schema;
pub mod toolpath;

pub use cl_data::{
    ArcDir, ArcPlane, ClEvent, CutterCompMode, DrillCycleKind, MotionRole, RotaryUnwindMode,
    WorkOffsetSlot,
};
pub use header_schema::{
    HEADER_KEY_DATUM_PIN, HEADER_KEY_EST_CYCLE, HEADER_KEY_GENERATOR,
    HEADER_KEY_PART_CENTER_FROM_PIN, HEADER_KEY_PROJECT, HEADER_KEY_ROTARY_4TH, HEADER_KEY_SAFE_Z,
    HEADER_KEY_SETUP, HEADER_KEY_STOCK, HEADER_KEY_TOOLS_USED, HEADER_KEY_WCS_FROM_PIN,
    HEADER_KEY_WCS_ZERO, HeaderCutterKind, HeaderToolSpec, ParsedToolSpecFields,
    detect_line_unit_suffix, format_header_field, infer_cutter_kind_from_description,
    parse_angle_deg, parse_dimension_mm, parse_dimension_with_unit, parse_tool_spec_kv_block,
    parse_tool_spec_kv_pairs_only, strip_prefix_ci, strip_suffix_ci,
};
pub use toolpath::{
    ClearingSubToolpath, DEFAULT_RAPID_RATE_MM_MIN, DrillCycleSpec, GeneratedToolpath,
    SegmentMotion3D, TabMarker3D, ToolpathBuilder, ToolpathSegment3D, ToolpathStats,
    VerticalArcMove, XyArcMove, expand_drill_cycle_segments, rebuild_segments_from_events,
};
