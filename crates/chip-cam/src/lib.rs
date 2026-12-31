//! Setups, Work Coordinate Systems (WCS), stock definitions, 2.5D B-Rep feature extraction,
//! Z-height hierarchy resolution, and CAM operation models (`chip-cam`).

pub(crate) mod avoid_regions;
pub(crate) mod boundary_preview;
pub use chip_cl::cl_data;
pub(crate) mod feed_opt;
pub(crate) mod fixture_avoidance;
pub(crate) mod heights;
pub(crate) mod machinability_advisor;
pub(crate) mod machinability_physics;
pub(crate) mod measurement;
pub(crate) mod nesting;
pub(crate) mod operation;
pub(crate) mod params;
pub(crate) mod reach_analysis;
pub(crate) mod rest2d;
pub(crate) mod rotary;
pub(crate) mod selection;
pub(crate) mod setup;
pub(crate) mod stock;
pub(crate) mod strategies;
pub mod surface3d;
pub use chip_cl::toolpath;
pub mod toolpath_inspect;
pub(crate) mod validation;
pub(crate) mod wcs;
pub(crate) mod workholding;

pub use boundary_preview::{
    BoundaryPreviewCache, BoundaryPreviewInput, BoundaryPreviewOverlay, SharedAvoidPreviewInput,
    resolve_rotary_window_for_preview,
};
pub use chip_bvh::TriMesh3D;
pub use chip_tools::{PostProfileRef, ProfileRefError};
pub use cl_data::{ArcDir, ArcPlane, ClEvent, CutterCompMode, DrillCycleKind, MotionRole};
pub use feed_opt::{
    internal_arc_feed_scale, optimize_toolpath_feedrates, rebuild_segments_from_events,
};
pub use fixture_avoidance::{
    ToolAssemblyPart, ToolAssemblyProfile, check_segment_fixture_collision,
    check_segments_fixture_collisions_par, route_toolpath_around_fixtures,
};
pub use heights::{HeightReference, HeightSpec, OperationHeights, ResolvedHeights, SetupHeights};
pub use machinability_advisor::{
    MachinabilityCheckKind, MachinabilityFinding, MachinabilityFix, MachinabilitySeverity,
    OperationMachinabilityContext, OperationMachinabilityReport, SetupMachinabilityReport,
    analyze_operation_machinability, analyze_setup_machinability, apply_machinability_fix,
};
pub use machinability_physics::{available_spindle_power_watts, effective_core_diameter_mm};
pub use measurement::snap_sketch_to_measure_target;
pub use nesting::{
    GrainDirectionRule, MAX_PATTERN_INSTANCES, MirrorPlane, PartPatternSpec, PartSelector,
    SheetNestOverflow, SheetNestPlacementRecord, SheetNestQuantity, SheetNestReport,
    SheetNestSharedTabPair, SheetNestSpec,
};
pub use operation::{
    EffectiveCuttingParams, Operation, OperationFeedOverrides, OperationKind, OperationStatus,
    ToolOperationClass, cutter_supports_operation,
};
pub use params::{
    Adaptive3DParams, AdaptiveClearingParams, AdaptiveCutDirection, AvoidRegionConfig,
    ChamferSourceMode, ChamferTraceMode, ChamferTraceParams, Contour2DParams, ContourCompensation,
    DEFAULT_AVOID_CLEARANCE_MM, Deburr3DParams, DovetailMode, DovetailParams, DrillBoreParams,
    EntryStrategy, FacingCutMode, FacingParams, FeedOptimizationConfig, HoldingTabsConfig,
    HoleMachiningMode, LinkingParams, MachiningBoundaryConfig, MachiningBoundaryMode,
    ManualTabAnchor, Parallel3DParams, ParallelCutDirection, PassesParams, Pencil3DParams,
    Pocket2DParams, PocketBoundaryMode, PocketPassOrder, PocketStrategyKind, RestMachiningConfig,
    RestMachiningMode, RetractPolicy, Rotary2LinearParams, Rotary4AxisPattern,
    Rotary4AxisSimParams, RotaryAxialBoundaryConfig, RotaryAxialBoundaryMode, RotaryCutDirection,
    RotaryPatternMode, RotaryTiltMode, Scallop3DParams, SharedAvoidRegion, SlotUndercutMode,
    SlotUndercutParams, SlotUndercutPreset, StrategyParams, TabPlacementMode, TabProfileKind,
    ThreadCutDirection, ThreadFormKind, ThreadHandedness, ThreadMillParams, ToolContainmentMode,
    Undercut3DParams, UndercutEntryMode, VCarveClearingKind, VCarveInlayMode, VCarveParams,
    Waterline3DParams, WaterlineOrderMode,
};
pub use reach_analysis::{
    ReachAnalysisResult, ReachHighlightEdge, ReachHighlightFace, ReachIssueKind, ReachSeverity,
    analyze_machinability_reach, compute_reach_cache_key, effective_non_rubbing_reach_mm,
};
pub use rest2d::{
    RegionSet2D, UpstreamSweptInput, clip_polyline_by_region_set, clip_polyline_outside_region_set,
    filter_upstream_for_indexed_angle, indexed_angles_match, normalize_indexed_angle_deg,
    swept_segment_capsule_2d, swept_toolpath_coverage_2d,
};
pub use rotary::{
    OperationRotaryMode, ResolvedRotaryConfig, ResolvedRotaryWindow, RotaryAxisKind, RotaryConfig,
    RotaryDirection, RotaryDriveMode, RotaryUnwindMode, build_indexed_virtual_setup,
    compute_index_angle_for_normal, cylindrical_to_wcs, resolve_rotary_window,
    rotary_chuck_guard_u, rotary_tailstock_guard_u, validate_toolpath_rotary_chuck_clearance,
    wcs_to_cylindrical,
};
pub use selection::{
    ChainDirectionArrow3D, ExtractedFeature25D, ExtractedSelectionSummary, GeometrySelectionItem,
    extract_rotary_selection_features, extract_selection_features,
    extract_selection_features_with_sketches,
};
pub use setup::{
    ProbedPinDatumSummary, ResolvedSetup, Setup, SetupModelTransform, SetupPartPlacement,
    cad_binding_to_sketch_face, resolve_sketch_world_frame, resolve_sketch_world_frame_with_doc,
    sketch_face_to_cad_binding,
};
pub use stock::{
    FixedBoxAxisAlign, FixedBoxXyAlign, FixedBoxZAlign, ResolvedStockGeometry, StockAxis,
    StockConfig, StockModeKind, StockTransform,
};
pub use strategies::{
    OperationGenRequest, generate_operation_toolpath, generate_operation_toolpath_with_fixtures,
    generate_operation_toolpath_with_rest,
    thread_mill::{
        compute_thread_mill_centerline_feed, compute_thread_minor_diameter_mm,
        resolve_thread_helix_kinematics,
    },
};
pub use surface3d::{
    PushCutterField, SurfaceCutterProfile, SurfaceMesh3D, build_3d_rest_mask, drop_cutter_z,
    drop_cutter_z_detailed_with_scratch, rect_region_2d, resolve_3d_boundary_config_detailed,
    resolve_3d_containment_region_detailed, simplify_3d_polyline_rdp, slice_surface_contours_z,
    stock_xy_region,
};
pub use toolpath::{
    ClearingSubToolpath, DEFAULT_RAPID_RATE_MM_MIN, DrillCycleSpec, GeneratedToolpath,
    SegmentMotion3D, TabMarker3D, ToolpathBuilder, ToolpathSegment3D, ToolpathStats,
    VerticalArcMove, XyArcMove, expand_drill_cycle_segments,
};
pub use toolpath_inspect::{
    DetectedEntryMode, ToolpathInspectContext, ToolpathInspectionReport, ToolpathSummaryReport,
    inspect_toolpath, summarize_toolpath,
};
pub use validation::{
    CamValidationIssue, CamValidationSeverity, validate_operation_extracted_geometry,
    validate_operation_strategy_and_rotary, validate_operation_undercut_depth,
};
pub use wcs::{
    AxisAnchor, BoxAnchor27, CamError, PinWcsZDatum, WcsAxisRef, WcsConfig, WcsFeaturePointRef,
    WcsOrientationMode, WcsOriginMode, WorkOffsetSlot, describe_wcs_origin_with_fixtures,
};
pub use workholding::{
    Block123Layout, Block123Orientation, Block123Standard, CLAMP_NOSE_OVERHANG_MARGIN_MM,
    FixtureBody, FixtureGridHoleKind, FixtureGridPattern, FixtureKind, FixturePlateClamp,
    FixturePlateClampFootprint2D, FixturePlateGridOverlay, FixturePlatePin, FixturePlatePreset,
    FixturePlateSlotIssue, FixturePlateSlotIssueKind, FixtureZRef, GridCoord, InceptionJawMode,
    ParallelsElevationSummary, ParallelsPreset, ParallelsSpec, ResolvedFixtureSolid,
    RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation, RotaryModulePlacement,
    RotaryModuleSpec, RotaryPresetDims, SetupBlock123Spec, VBlockAxis, VBlockSeatMode,
    VBlockSeatingSummary, VBlockSpec, VBlockStockProfile, ViseClampAxis, ViseFixedSide, VisePreset,
    VisePresetDims, WorkholdingValidationIssue, WorkholdingValidationSeverity, grid_coord_to_xy_mm,
    hole_kind_at, nearest_grid_coord_of_kind, resolve_fixture_body_for_stock,
    resolve_fixture_body_with_plate_shift, resolve_setup_fixtures,
    resolve_setup_fixtures_parametric, validate_fixture_plate_slots,
};

#[cfg(test)]
mod tapered_strategy_tests;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind, find_same_diameter_holes};
    use chip_fixtures::sample_multi_feature_bracket_step;
    use chip_math::{ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, approx_eq};

    use super::*;

    #[test]
    fn box_anchor_27_produces_27_distinct_stock_points() {
        use chip_math::{Aabb3, DVec3};

        let aabb = Aabb3::new(DVec3::new(-45.0, -35.0, -20.0), DVec3::new(45.0, 35.0, 0.0));
        let anchors = BoxAnchor27::all_27();
        assert_eq!(anchors.len(), 27);
        let pts: Vec<DVec3> = anchors.iter().map(|a| a.eval_on_aabb(&aabb)).collect();
        for i in 0..pts.len() {
            for j in (i + 1)..pts.len() {
                assert!(
                    pts[i].distance(pts[j]) > 1.0,
                    "anchors {:?} and {:?} collapsed to same point {:?}",
                    anchors[i],
                    anchors[j],
                    pts[i]
                );
            }
        }
    }

    #[test]
    fn extracts_25d_features_preserves_arcs_infers_z_heights_and_enforces_hierarchy() {
        let step = sample_multi_feature_bracket_step(false).unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();

        let mut setup = Setup::new("setup_1", "Op 1", WorkOffsetSlot::G54);
        // Anchor WCS at Model Bottom-Front-Left `(0, 0, 0)` so WCS Z matches CAD Z `(0..20 mm)`
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
        };
        let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

        // 1. Select Pocket A floor at Z = 12.0 mm (which has an inner Ø10mm blind bore loop!)
        let pkt_a_floor = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && approx_eq(origin_mm.z, 12.0, 1e-2) && !f.inner_loops.is_empty()
                )
            })
            .unwrap();

        let pkt_summary = extract_selection_features(
            &doc,
            &resolved,
            &[GeometrySelectionItem::PlanarFace {
                binding: doc.bind_face(pkt_a_floor.id).unwrap(),
            }],
        )
        .unwrap();

        assert!(approx_eq(pkt_summary.inferred_bottom_z_wcs, 12.0, 0.02));
        assert!(approx_eq(pkt_summary.inferred_top_z_wcs, 20.0, 0.05));
        match &pkt_summary.features[0] {
            ExtractedFeature25D::PlanarFace {
                outer_boundary_wcs,
                inner_islands_wcs,
                ..
            } => {
                assert!(outer_boundary_wcs.closed);
                assert_eq!(inner_islands_wcs.len(), 1);
                // Inner circular mouth must preserve true `ArcSegment2D::Arc` segments!
                assert!(
                    inner_islands_wcs[0]
                        .segments
                        .iter()
                        .all(|s| matches!(s, ArcSegment2D::Arc { .. }))
                );
            }
            other => panic!("expected PlanarFace feature, got {other:?}"),
        }

        // 2. Select all Ø6mm holes via `find_same_diameter_holes` and verify deduplication to 4 Hole25Ds
        let r3_seed = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Cylinder {
                        radius_mm,
                        is_internal: true,
                        ..
                    } if approx_eq(radius_mm, 3.0, 1e-3)
                )
            })
            .unwrap()
            .id;
        let hole_items: Vec<GeometrySelectionItem> =
            find_same_diameter_holes(&doc, r3_seed, 1e-3, 1e-3)
                .into_iter()
                .map(|fid| GeometrySelectionItem::CylindricalHole {
                    binding: doc.bind_face(fid).unwrap(),
                })
                .collect();

        let hole_summary = extract_selection_features(&doc, &resolved, &hole_items).unwrap();
        assert_eq!(hole_summary.features.len(), 4);
        assert_eq!(hole_summary.highlight_faces.len(), 8);
        assert!(approx_eq(hole_summary.inferred_top_z_wcs, 20.0, 0.05));
        assert!(approx_eq(hole_summary.inferred_bottom_z_wcs, 0.0, 0.05));

        // 3. Valid OperationHeights resolve cleanly; inverted Top < Bottom fails explicitly!
        let mut op_heights = OperationHeights::default();
        let valid_h = ResolvedHeights::resolve(
            &op_heights,
            &resolved.model_aabb_wcs,
            &resolved.stock.aabb_wcs(),
            resolved.clearance_z_wcs,
            resolved.retract_z_wcs,
            pkt_summary.inferred_top_z_wcs,
            pkt_summary.inferred_bottom_z_wcs,
        )
        .unwrap();
        assert!(valid_h.clearance_z_wcs >= valid_h.retract_z_wcs);
        assert!(valid_h.top_z_wcs > valid_h.bottom_z_wcs);

        op_heights.bottom = HeightSpec::new(HeightReference::StockTop, 5.0);
        let err = ResolvedHeights::resolve(
            &op_heights,
            &resolved.model_aabb_wcs,
            &resolved.stock.aabb_wcs(),
            resolved.clearance_z_wcs,
            resolved.retract_z_wcs,
            pkt_summary.inferred_top_z_wcs,
            pkt_summary.inferred_bottom_z_wcs,
        )
        .unwrap_err();
        assert!(matches!(err, CamError::HeightHierarchyViolation { .. }));
    }
}
