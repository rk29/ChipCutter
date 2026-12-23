//! Declarative sample & tutorial registry unifying raw asset bytes, metadata, and
//! [`ProjectDocument`] builders across `chip-cli` and `chip-gui`.

use chip_cad::{CadDocument, CadKernel, ModelTransform, MonstertruckKernel, TopologyGraph};
use chip_cam::OperationStatus;
use chip_fixtures::{
    SampleStepError, format_builtin_sample_uri, sample_batch_clamp_plate_step_bytes,
    sample_cam_torture_block_step, sample_curved_deburr_overhang_step_bytes,
    sample_dovetail_rail_keyway_step_bytes, sample_eccentric_crankshaft_stl_bytes,
    sample_handed_mounting_bracket_step_bytes, sample_helical_flute_shaft_stl_bytes,
    sample_indexed_4sided_bar_step_bytes, sample_keepout_clamp_plate_step_bytes,
    sample_machined_plate_step, sample_multi_feature_bracket_step,
    sample_multibody_oriented_part_step_bytes, sample_nested_l_gusset_step_bytes,
    sample_overhang_flange_step, sample_radial_clamp_lug_step_bytes,
    sample_reach_measure_bosses_step_bytes, sample_relief_wave_obj_text,
    sample_revised_part_pair_step, sample_rotary_shaft_stl_bytes, sample_router_panel_dxf,
    sample_sculpted_dome_stl_bytes, sample_sculpted_mount_3mf_bytes,
    sample_sloped_boss_stepped_pocket_step, sample_step_stop_fixture_stl_bytes,
    sample_svg_badge_bytes, sample_threaded_manifold_step, sample_triple_helix_loft_stl_bytes,
    sample_two_sided_vise_part_stl_bytes, sample_undercut_deburr_block_step_bytes,
    tutorial_adaptive_pocket_step, tutorial_chamfer_engrave_block_step,
    tutorial_contour_plate_step, tutorial_drill_bore_plate_step, tutorial_facing_billet_step,
    tutorial_indexed_4side_block_step, tutorial_pocket_block_step, tutorial_yup_bracket_stl_bytes,
};
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_project::{
    ModelEntry, ProjectDocument, compute_sha256_hex, rebind_project_to_reloaded_cad,
};
use chip_tools::Tool;

use crate::{
    build_adaptive_rest_demo_project, build_aluminum_6063_deep_bore_project,
    build_batch_rectangular_array_project, build_cam_torture_project,
    build_curved_deburr_3d_project, build_dovetail_rail_keyway_project,
    build_engraved_nameplate_demo_project, build_feed_opt_pocket_project,
    build_fixture_plate_dowel_flip_project, build_flip_jig_softjaws_project,
    build_indexed_model_bounds_project, build_keepout_clamps_project,
    build_mesh_3mf_bracket_project, build_mirrored_pair_brackets_project,
    build_multi_feature_bracket_project, build_multi_setup_oriented_stock_project,
    build_polar_radial_array_project, build_pure2d_router_panel_demo_project,
    build_reach_measure_bosses_project, build_relief_wave_mesh_project,
    build_revision_v1_demo_project, build_rotary_b_axis_fixture_project,
    build_rotary_crankshaft_fixture_project, build_rotary_helical_flute_project,
    build_rotary_shaft_preview_project, build_rotary_wrapped_engraving_project,
    build_sculpted_mesh_dome_project, build_sheet_nesting_shared_tabs_project,
    build_svg_badge_sign_project, build_thread_mill_manifold_project,
    build_triple_helix_overhang_project, build_tutorial_3d_adaptive_waterline_project,
    build_tutorial_3d_surface_finishing_project, build_tutorial_16_tilted_step_project,
    build_tutorial_16_yup_stl_project, build_tutorial_adaptive_rest_project,
    build_tutorial_chamfer_trace_project, build_tutorial_contour_project,
    build_tutorial_drill_bore_project, build_tutorial_facing_project,
    build_tutorial_indexed_step_multiface_project, build_tutorial_pocket_project,
    build_tutorial_rotary_4axis_flowline_project, build_tutorial_rotary_axial_parallel_project,
    build_tutorial_vcarve_inlay_project, build_two_sided_vise_workholding_project,
    build_undercut_deburr_block_project, build_vcarve_sign_and_inlay_demo_project,
    build_yup_stl_rescue_project,
};

/// Asset format produced by a [`SampleId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SampleAssetKind {
    /// No external geometry file; pure-2D / procedural sketch project only.
    None,
    /// ISO 10303-21 STEP B-Rep model.
    Step,
    /// Binary STL triangle mesh.
    Stl,
    /// Wavefront OBJ triangle/quad mesh.
    Obj,
    /// 3MF OPC ZIP archive mesh.
    ThreeMf,
    /// 2D DXF vector drawing.
    Dxf,
    /// 2D SVG vector artwork.
    Svg,
}

impl SampleAssetKind {
    pub const fn is_3d_mesh(self) -> bool {
        matches!(self, Self::Stl | Self::Obj | Self::ThreeMf)
    }

    pub const fn format_label(self) -> &'static str {
        match self {
            Self::None => "Pure-2D",
            Self::Step => "STEP",
            Self::Stl => "STL",
            Self::Obj => "OBJ",
            Self::ThreeMf => "3MF",
            Self::Dxf => "DXF",
            Self::Svg => "SVG",
        }
    }
}

/// Optional GUI focus / viewport defaults applied after seeding a sample project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleFocusHint {
    Default,
    Operation {
        op_idx: usize,
        geometry_tab: bool,
    },
    LastOperationPasses,
    SetupFixtures,
    SketchEntity {
        sketch_idx: usize,
        entity_idx: usize,
    },
}

/// Canonical identifier for every built-in ChipCutter sample & tutorial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SampleId {
    // Core GUI & CLI 3D STEP/Mesh Demos
    MachinedPlate,
    MultiFeatureBracket,
    MultiFeatureBracketTilted,
    CamTortureBlock,
    AdaptiveRestDemo,
    RevisionDemoV1,
    SculptedMeshDome,
    ReliefWaveMesh,
    RotaryIndexedShaft,
    RotaryHelicalFlute,
    ThreadMillManifold,
    TwoSidedViseWorkholding,
    UndercutAndDeburrBlock,
    FeedOptPocket,
    FlipJigSoftJaws,
    CurvedDeburr3D,
    DovetailRailKeyway,
    Mesh3mfBracket,
    KeepOutClamps,
    IndexedModelBounds,
    FixturePlateDowelFlip,
    RotaryCrankshaftFixture,
    RotaryBAxisFixture,
    MultiSetupOrientedStock,
    TripleHelixOverhang,
    ReachMeasureBosses,
    YupStlRescue,
    SheetNestingSharedTabs,
    MirroredPairBrackets,
    BatchRectangularArray,
    PolarRadialArray,

    // Pure-2D / Vector / Procedural Demos
    SvgBadgeSign,
    RotaryWrappedEngraving,
    Pure2dRouterPanel,
    EngravedNameplate,
    VCarveSignAndInlay,
    Aluminum6063DeepBore,

    // CLI Tutorial Starters
    TutorialFacing,
    TutorialContour,
    TutorialPocket,
    TutorialDrillBore,
    TutorialAdaptiveRest,
    TutorialChamferTrace,
    TutorialVCarveMedial,
    TutorialVCarveInlay,
    Tutorial3dAdaptiveWaterline,
    Tutorial3dSurfaceFinishing,
    TutorialRotaryAxialParallel,
    TutorialIndexedStep,
    TutorialRotary4AxisFlowline,
    TutorialReloadV2,
    TutorialOrientStl,
    TutorialOrientStep,
    TutorialDeburrBoss,
    TutorialDeburrFlange,
}

/// Filter categories in the Sample Projects Gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SampleCategory {
    #[default]
    All,
    Step3D,
    Mesh3D,
    Pure2dSketch,
    VCarveTypography,
}

impl SampleCategory {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Step3D,
        Self::Mesh3D,
        Self::Pure2dSketch,
        Self::VCarveTypography,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All Samples",
            Self::Step3D => "3D STEP Solids",
            Self::Mesh3D => "3D Meshes",
            Self::Pure2dSketch => "Pure-2D & DXF",
            Self::VCarveTypography => "V-Carve & Text",
        }
    }

    pub const fn short_tag(self) -> &'static str {
        match self {
            Self::All => "Sample",
            Self::Step3D => "3D STEP",
            Self::Mesh3D => "3D Mesh",
            Self::Pure2dSketch => "Pure-2D",
            Self::VCarveTypography => "V-Carve",
        }
    }
}

/// Welcome Gallery & docs presentation metadata owned directly by [`SampleSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleGalleryMeta {
    /// Published gallery & docs slug (`docs/samples/<slug>.md`, `assets/sample_thumbs/<slug>.jpg`).
    /// Always resolves back to this [`SampleId`] via [`SampleCatalog::find_by_slug`].
    pub gallery_slug: &'static str,
    pub category: SampleCategory,
    /// Deterministic display order in the Sample Projects Gallery (`0` = first).
    pub order: u16,
    pub title: &'static str,
    pub badge: &'static str,
    pub summary: &'static str,
}

/// Declarative metadata record for one entry in [`SAMPLE_CATALOG`].
#[derive(Debug, Clone, Copy)]
pub struct SampleSpec {
    pub id: SampleId,
    pub canonical_slug: &'static str,
    pub aliases: &'static [&'static str],
    /// Optional non-gallery docs/CLI slug (e.g., `"revision-v2"` for `TutorialReloadV2`).
    pub docs_slug: Option<&'static str>,
    pub gallery: Option<SampleGalleryMeta>,
    pub asset_kind: SampleAssetKind,
    pub default_filename: &'static str,
    pub load_status_message: &'static str,
    pub focus_hint: SampleFocusHint,
    pub prefer_tridexel_sim: bool,
    pub show_fixtures: bool,
    pub hide_27pt_dots: bool,
    pub auto_generate_and_sim: bool,
}

impl SampleSpec {
    /// Returns the published gallery/docs slug (falling back to `docs_slug`, then `canonical_slug`).
    pub const fn gallery_slug(&self) -> &'static str {
        if let Some(meta) = self.gallery {
            meta.gallery_slug
        } else if let Some(slug) = self.docs_slug {
            slug
        } else {
            self.canonical_slug
        }
    }

    /// Returns the gallery card metadata if this entry appears in the Welcome Gallery.
    pub const fn gallery_meta(&self) -> Option<&SampleGalleryMeta> {
        self.gallery.as_ref()
    }
}

/// Complete declarative table of all built-in ChipCutter samples & tutorials.
pub const SAMPLE_CATALOG: &[SampleSpec] = &[
    SampleSpec {
        id: SampleId::MachinedPlate,
        canonical_slug: "machined-plate",
        aliases: &["sample-plate", "plate"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "sample-plate",
            category: SampleCategory::Step3D,
            order: 8,
            title: "CNC Mounting Plate (Blank STEP Sandbox)",
            badge: "Unseeded 3D STEP",
            summary: "Clean unseeded machined STEP mounting plate for practicing interactive 3D face, loop, and hole picking from scratch.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_machined_plate.step",
        load_status_message: "Generating & tessellating sample CNC mounting plate STEP model…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::MultiFeatureBracket,
        canonical_slug: "multi-feature-bracket",
        aliases: &["multi-feature", "bracket"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "multi-feature",
            category: SampleCategory::Step3D,
            order: 5,
            title: "Prismatic Multi-Feature Bracket",
            badge: "3D STEP · G54",
            summary: "Clean starter 3D STEP bracket demonstrating planar face pocketing, through-hole drilling, and outer contour profiling.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_multi_feature_bracket.step",
        load_status_message: "Generating Milestone 2 multi-feature bracket STEP fixture (tilted=false)…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: true,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::MultiFeatureBracketTilted,
        canonical_slug: "multi-feature-bracket-tilted",
        aliases: &["tilted-bracket", "tilted"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "tilted-bracket",
            category: SampleCategory::Step3D,
            order: 6,
            title: "30°-Tilted WCS Alignment Bracket",
            badge: "Tilted SE(3) WCS",
            summary: "Demonstrates aligning Setup WCS +Z/+X directly onto a 30°-tilted STEP solid face with tight rotated 27-point stock bounds.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_multi_feature_tilted.step",
        load_status_message: "Generating Milestone 2 multi-feature bracket STEP fixture (tilted=true)…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: true,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::CamTortureBlock,
        canonical_slug: "cam-torture",
        aliases: &["torture"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "cam-torture",
            category: SampleCategory::Step3D,
            order: 0,
            title: "CAM Torture Block (8 Operations)",
            badge: "3D STEP · G54",
            summary: "Machined B-Rep block exercising Facing, Pocket + Island, Open Shoulder, Helical Bore, 4x Peck Drills, Profile + Tabs, and 45° Bevel Chamfer.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_cam_torture_block.step",
        load_status_message: "Generating Milestone 3 CAM Torture Block STEP fixture (island pocket, open step, Ø18 bore, 45° bevel)…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 1,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::AdaptiveRestDemo,
        canonical_slug: "adaptive-rest-demo",
        aliases: &["adaptive-rest", "adaptive"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "adaptive-rest",
            category: SampleCategory::Step3D,
            order: 1,
            title: "2D Adaptive Clearing + Rest Machining",
            badge: "Trochoidal · Rest DAG",
            summary: "High-speed constant-engagement Ø10mm Adaptive roughing followed by Ø4mm Rest Pocket & Rest Contour corner cleanup.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_cam_torture_block.step",
        load_status_message: "Generating Milestone 6 2D Adaptive + Rest Machining STEP job…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 3,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::RevisionDemoV1,
        canonical_slug: "14-reload-v1",
        aliases: &["14-associative-step-reload", "reload-v1", "revision-v1"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "revision-v1",
            category: SampleCategory::Step3D,
            order: 7,
            title: "Associative CAD Revision Reload (v1 -> v2)",
            badge: "Associative B-Rep",
            summary: "Loads Revision v1; use 'Reload Rev v2' here or in Command Palette to watch fuzzy feature re-binding and orphan detection.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_revision_part_v1.step",
        load_status_message: "Generating Milestone 5 CAD Revision v1 STEP fixture & seeding CAM job…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 1,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::SculptedMeshDome,
        canonical_slug: "08-mesh-surfacing",
        aliases: &["08-sculpted-dome", "mesh-dome", "sculpted-dome", "dome"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "mesh-dome",
            category: SampleCategory::Mesh3D,
            order: 9,
            title: "Sculpted Dome (Watertight STL Mesh)",
            badge: "3D STL · 3 Ops",
            summary: "R25mm hemisphere seated on a 70×70×8mm pedestal with 3D Adaptive Roughing, 3D Waterline Semi-Finish, and Ø3mm 3D Pencil Fillet Cleanup.",
        }),
        asset_kind: SampleAssetKind::Stl,
        default_filename: "sculpted_dome.stl",
        load_status_message: "Generating watertight Sculpted Dome (STL Mesh) sample…",
        focus_hint: SampleFocusHint::LastOperationPasses,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::ReliefWaveMesh,
        canonical_slug: "relief-wave-mesh",
        aliases: &["mesh-wave", "relief-wave", "wave"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "mesh-wave",
            category: SampleCategory::Mesh3D,
            order: 10,
            title: "Relief Wave (OBJ Mesh Finishing)",
            badge: "3D OBJ · 3 Ops",
            summary: "80×60×15mm sculpted wave relief showcasing 3D Adaptive Roughing, 45° 3D Parallel Raster Finishing, and 3D Constant-Scallop Finishing.",
        }),
        asset_kind: SampleAssetKind::Obj,
        default_filename: "relief_wave.obj",
        load_status_message: "Generating Relief Wave (OBJ Mesh) 3D finishing sample…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 1,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::RotaryIndexedShaft,
        canonical_slug: "09-rotary-shaft",
        aliases: &["11-indexed-shaft", "rotary-shaft", "rotary", "4th-axis"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "rotary-shaft",
            category: SampleCategory::Mesh3D,
            order: 11,
            title: "Rotary Indexed Shaft (4th-Axis A)",
            badge: "4th-Axis · 5 Ops",
            summary: "Ø40×80mm shaft with continuous Z+X+A spiral surfacing over a collar & 3-lobe cam plus 4-sided Indexed 3+1 wrenching flats (0°/90°/180°/270°).",
        }),
        asset_kind: SampleAssetKind::Stl,
        default_filename: "rotary_shaft.stl",
        load_status_message: "Generating Rotary Indexed Shaft (4th-Axis A) sample…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::RotaryHelicalFlute,
        canonical_slug: "10-simultaneous-4axis",
        aliases: &[
            "10-helical-flute",
            "rotary-4axis",
            "helical-flute",
            "4axis-sim",
        ],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "rotary-4axis",
            category: SampleCategory::Mesh3D,
            order: 13,
            title: "Simultaneous 4-Axis Helical Flute",
            badge: "X+Y+Z+A · 2 Ops",
            summary: "Ø40×80mm 3-start helical flute shaft machined with simultaneous X+Y+Z+A off-centerline auto-tilted roughing and finishing (G93).",
        }),
        asset_kind: SampleAssetKind::Stl,
        default_filename: "helical_flute_shaft.stl",
        load_status_message: "Generating Simultaneous 4-Axis Helical Flute (X+Y+Z+A) sample…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 1,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::ThreadMillManifold,
        canonical_slug: "18-thread-milling",
        aliases: &[
            "18-threaded-manifold",
            "thread-mill",
            "thread-milling",
            "threaded-manifold",
        ],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "thread-mill",
            category: SampleCategory::Step3D,
            order: 14,
            title: "Threaded Manifold Block (Helical Thread Milling)",
            badge: "Thread Mill · 6 Ops",
            summary: "80×60×20mm aluminum manifold with facing, boss deck clearing, helical pilot boring, internal M8×1.25 & 1/4-20 UNC threads, and external M12×1.75 boss threading.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "18-threaded-manifold.step",
        load_status_message: "Generating Threaded Manifold Block STEP fixture (M8×1.25, 1/4-20 UNC, External M12×1.75)…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 3,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::TwoSidedViseWorkholding,
        canonical_slug: "two-sided-vise",
        aliases: &["two-sided", "workholding", "soft-jaws"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "two-sided-vise",
            category: SampleCategory::Mesh3D,
            order: 15,
            title: "Two-Sided Vise & Soft-Jaw Bracket (G54 -> G55)",
            badge: "Workholding · Carryover",
            summary: "Two-sided aluminum bracket showcasing Setup 1 vise + parallels + toe clamps with automatic rapid-lift avoidance and Setup 2 180° flip Tri-Dexel stock carryover in soft jaws.",
        }),
        asset_kind: SampleAssetKind::Stl,
        default_filename: "two_sided_vise_bracket.stl",
        load_status_message: "Generating Two-Sided Vise & Soft-Jaw Workholding sample (Setup 1 G54 Vise + Toe Clamps -> Setup 2 G55 Flip Carryover)…",
        focus_hint: SampleFocusHint::SetupFixtures,
        prefer_tridexel_sim: false,
        show_fixtures: true,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::UndercutAndDeburrBlock,
        canonical_slug: "22-undercut-block",
        aliases: &[
            "22-undercut-deburr-block",
            "undercut-deburr",
            "undercut-block",
            "undercut",
            "deburr3d",
        ],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "undercut-deburr",
            category: SampleCategory::Step3D,
            order: 16,
            title: "Undercut & 3D Deburr Block (T-Slot, Dovetail, Lollipop)",
            badge: "Undercut · Tri-Dexel · 6 Ops",
            summary: "100×80×28mm aluminum block exercising Facing, Pre-Slot Throats, DIN 650 M8 T-Slot, 60° Dovetail guideway, Lollipop 3D overhang undercut, and 3D Edge Deburr & Back-Chamfer.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_undercut_deburr_block.step",
        load_status_message: "Generating Undercut & 3D Deburr Block STEP fixture (M8 T-Slot, 60° Dovetail, Lollipop Overhang, & 3D Deburr)…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 3,
            geometry_tab: false,
        },
        prefer_tridexel_sim: true,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::FeedOptPocket,
        canonical_slug: "20-feed-opt",
        aliases: &["20-feed-opt-pocket", "feed-opt", "feed-opt-pocket"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "feed-opt-pocket",
            category: SampleCategory::Step3D,
            order: 17,
            title: "Feed-Optimized Adaptive Pocket (Engagement Telemetry)",
            badge: "Feed-Opt · Corners & Arcs",
            summary: "Sharp-corner island pocket with Engagement-Aware Feed Optimization (corner lookahead deceleration, internal-arc scaling, and radial chip-thinning boost).",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "20-feed-opt-pocket.step",
        load_status_message: "Generating Feed-Optimized Adaptive Pocket STEP fixture (sharp corners + Ø16 mm boss)…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::FlipJigSoftJaws,
        canonical_slug: "flip-jig-softjaws",
        aliases: &["flip-jig"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "flip-jig-softjaws",
            category: SampleCategory::Step3D,
            order: 18,
            title: "Flip-Jig Dowel Pins & Auto Soft-Jaw Setup (G54–G56)",
            badge: "Spoilboard · 3 Setups",
            summary: "Contour plate on a Spoilboard with Flip-Jig TwoOnAxis registration pins + poka-yoke offset, Setup 2 180° flip carryover, and Setup 3 generated Auto Soft-Jaw machining.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "02-contour-plate.step",
        load_status_message: "Generating Flip-Jig Dowel Pins & Auto Soft-Jaw Setup sample (Spoilboard + G54/G55/G56)…",
        focus_hint: SampleFocusHint::SetupFixtures,
        prefer_tridexel_sim: true,
        show_fixtures: true,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::CurvedDeburr3D,
        canonical_slug: "curved-deburr-3d",
        aliases: &["curved-deburr"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "curved-deburr-3d",
            category: SampleCategory::Step3D,
            order: 19,
            title: "3D Curved Arch & Underside Deburring (3 Cutters)",
            badge: "Deburr3D · Tri-Dexel",
            summary: "Non-planar curved arch & overhang part exercising Deburr3D across ChamferMill (FlatBvh inside-corner wall trimming), BallEndmill, and Lollipop underside back-chamfering.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_curved_deburr_overhang.step",
        load_status_message: "Generating 3D Curved Arch & Underside Deburring STEP fixture (ChamferMill, BallEndmill, Lollipop)…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 3,
            geometry_tab: false,
        },
        prefer_tridexel_sim: true,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::DovetailRailKeyway,
        canonical_slug: "dovetail-rail-keyway",
        aliases: &["dovetail-rail"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "dovetail-rail-keyway",
            category: SampleCategory::Step3D,
            order: 20,
            title: "External 60° Dovetail Rail & Blind Entry-Bore Keyway",
            badge: "ExternalRail · EntryBore",
            summary: "90×50×22mm slide block sequencing Facing, Ø8mm Entry Bore, blind Keyway via EntryBoreCenter, and dual-flank External 60° Dovetail Rail milling in Tri-Dexel mode.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_dovetail_rail_keyway.step",
        load_status_message: "Generating External 60° Dovetail Rail & Blind Entry-Bore Keyway STEP fixture…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 3,
            geometry_tab: false,
        },
        prefer_tridexel_sim: true,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::Mesh3mfBracket,
        canonical_slug: "08-bracket-3mf",
        aliases: &["mesh-3mf-bracket", "mesh-3mf", "3mf-bracket"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "mesh-3mf-bracket",
            category: SampleCategory::Mesh3D,
            order: 22,
            title: "Sculpted Mount Bracket (Unit-Aware 3MF Mesh)",
            badge: "3D 3MF · 2 Ops",
            summary: "80×56×20mm watertight millimeter .3mf sculpted mounting bracket machined with 3D Adaptive Roughing and 3D Constant-Scallop Finishing.",
        }),
        asset_kind: SampleAssetKind::ThreeMf,
        default_filename: "08-bracket.3mf",
        load_status_message: "Generating Sculpted Mount Bracket (.3mf unit-aware mesh) sample…",
        focus_hint: SampleFocusHint::LastOperationPasses,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::KeepOutClamps,
        canonical_slug: "keepout-clamps",
        aliases: &["keepout", "avoid-clamps"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "keepout-clamps",
            category: SampleCategory::Step3D,
            order: 23,
            title: "Clamp & Boss Keep-Out Plate (Avoid / Keep-Out Regions)",
            badge: "Shared Avoid · 4 Ops",
            summary: "100×70×18mm filleted plate on MDF spoilboard with two overhanging toe clamps and a sketched central boss bundled into a Shared Keep-Out region across Facing, 3D Adaptive (Model Bounds), 3D Parallel, plus Avoid-All-Fixtures Contour.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_keepout_clamp_plate.step",
        load_status_message: "Generating Clamp & Boss Keep-Out Plate STEP fixture (Shared Avoid Region + Toe Clamps + Boss Keep-Out)…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: true,
        },
        prefer_tridexel_sim: false,
        show_fixtures: true,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::IndexedModelBounds,
        canonical_slug: "indexed-model-bounds",
        aliases: &["model-bounds", "indexed-bar"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "indexed-model-bounds",
            category: SampleCategory::Step3D,
            order: 24,
            title: "Indexed 4-Sided Bar (Model Bounds & Auto-Rotate 3+1)",
            badge: "3+1 Indexed · Center-Z",
            summary: "70×30×30mm 4-sided sculpted STEP bar in Fixed-Box Center-Z stock on the A-axis, showcasing Model Bounds signed per-side offsets and automatic viewport rotation across 0°/90°/180°/270°.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_indexed_4sided_bar.step",
        load_status_message: "Generating Indexed 4-Sided Bar STEP fixture (Fixed-Box Center-Z + Model Bounds & Auto-Rotate 3+1)…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: true,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::FixturePlateDowelFlip,
        canonical_slug: "fixture-plate-dowel-flip",
        aliases: &["fixture-plate", "plate-flip"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "fixture-plate-dowel-flip",
            category: SampleCategory::Step3D,
            order: 25,
            title: "Modular Fixture Plate & Dowel-Pin Flip (SMW 20mm)",
            badge: "3 Setups · Probed WCS",
            summary: "Rough-stock 3-setup dowel flip workflow: Vise Dowel-Prep at exact N×20mm pitch -> SMW 20mm Modular Plate Op 1 (probed Pin 1 WCS @ Plate Top, localized facing, perimeter tabs) -> 180° Flipped Plate Op 2 carryover.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sample_machined_plate.step",
        load_status_message: "Generating Modular Fixture Plate & Dowel-Pin Flip 3-setup STEP workflow (SMW 20mm plate + probed Pin 1 WCS + localized facing + tabs)…",
        focus_hint: SampleFocusHint::SetupFixtures,
        prefer_tridexel_sim: true,
        show_fixtures: true,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::SvgBadgeSign,
        canonical_slug: "13-pure2d-svg",
        aliases: &["13-badge-logo", "pure2d-svg", "svg-badge", "svg-badge-sign"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "svg-badge",
            category: SampleCategory::Pure2dSketch,
            order: 21,
            title: "Pure-2D SVG Badge Sign (96 DPI Bézier Biarcs)",
            badge: "Zero-STEP · SVG · G2/G3",
            summary: "Pure-2D badge imported directly from 96 DPI cubic Bézier SVG with nested counter-islands, annular Pocket, V-Carve accents, and outer Contour + Tabs emitting true G2/G3 arcs.",
        }),
        asset_kind: SampleAssetKind::Svg,
        default_filename: "13-badge-logo.svg",
        load_status_message: "Loaded Pure-2D SVG Badge Sign (96 DPI cubic Bézier biarcs — Emblem Pocket + Island, V-Carve Accents, Outer Contour + Tabs).",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: true,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::RotaryWrappedEngraving,
        canonical_slug: "09-rotary-wrap",
        aliases: &[
            "10-rotary-wrap",
            "rotary-wrap",
            "wrap-cylinder",
            "wrapped-engraving",
        ],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "rotary-wrap",
            category: SampleCategory::VCarveTypography,
            order: 12,
            title: "Wrapped Rotary Engraving (Z+X+A)",
            badge: "Wrap 2D · 2 Ops",
            summary: "Wraps bold TrueType 'CHIP' V-Carving and a rounded circumferential flute onto a Ø40×80mm cylinder for 4-axis G93 or swapped-axis GRBL rotaries.",
        }),
        asset_kind: SampleAssetKind::None,
        default_filename: "rotary_wrapped_engraving.chip.toml",
        load_status_message: "Loaded Wrapped Rotary Engraving (Z+X+A — Ø40×80mm cylinder, wrapped 'CHIP' V-Carve + circumferential flute pocket).",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::Pure2dRouterPanel,
        canonical_slug: "13-pure2d-dxf",
        aliases: &[
            "13-pure2d-dxf-svg-workflow",
            "pure2d-dxf",
            "pure-2d",
            "pure2d",
            "panel",
        ],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "pure-2d",
            category: SampleCategory::Pure2dSketch,
            order: 4,
            title: "Pure-2D CNC Router Front Panel (.dxf)",
            badge: "Zero-STEP · DXF",
            summary: "Sheet-stock front panel imported directly from AutoCAD DXF with connector cutouts, mounting holes, and outer perimeter tabs.",
        }),
        asset_kind: SampleAssetKind::Dxf,
        default_filename: "13-router-panel.dxf",
        load_status_message: "Loaded Pure-2D CNC Router Front Panel (.dxf, zero STEP files — 4 operations: Holes, Island Pocket, Vent Slot, Outer Profile + Tabs).",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 1,
            geometry_tab: true,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::EngravedNameplate,
        canonical_slug: "engraved-nameplate",
        aliases: &["nameplate"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "nameplate",
            category: SampleCategory::VCarveTypography,
            order: 3,
            title: "Engraved Nameplate (TrueType + Hershey)",
            badge: "Typography · Bolt Circle",
            summary: "Parametric R10 filleted plate with 6x Bolt Circle, TrueType outline lettering with counter-islands, and 1-pass Hershey serial engraving.",
        }),
        asset_kind: SampleAssetKind::None,
        default_filename: "engraved_nameplate.chip.toml",
        load_status_message: "Loaded Engraved Nameplate + Dual-Mode Typography Demo (Bolt Circle Drill, Ø22 Bore, DejaVuSans-Bold 'CHIP' Pocket, Hershey 1-Pass 'S/N 2026-08' Trace, R10 Plaque + Tabs).",
        focus_hint: SampleFocusHint::SketchEntity {
            sketch_idx: 0,
            entity_idx: 3,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::VCarveSignAndInlay,
        canonical_slug: "vcarve-sign-and-inlay",
        aliases: &["vcarve", "vcarve-sign"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "vcarve",
            category: SampleCategory::VCarveTypography,
            order: 2,
            title: "V-Carve Sign & Mated Male V-Inlay",
            badge: "Two-Stage T1+T8 · G54/G55",
            summary: "Hardwood plaque with Ø6mm Flat Endmill Stage 1 pocket clearing + 60° V-Bit Stage 2 bevels/corners and mirrored Male V-Inlay plug.",
        }),
        asset_kind: SampleAssetKind::None,
        default_filename: "vcarve_sign_and_inlay.chip.toml",
        load_status_message: "Loaded V-Carve Sign & Mated V-Inlay Plug Demo (Setup 1: Two-Stage Ø6mm + 60° V-Bit Crest & 'CHIP' + Medial 'CAM v2' + Plaque Tabs; Setup 2: Mirrored Male V-Inlay Plug).",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::RotaryCrankshaftFixture,
        canonical_slug: "rotary-crankshaft-fixture",
        aliases: &["29-crankshaft-rotary", "crankshaft-rotary", "crankshaft"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "rotary-crankshaft-fixture",
            category: SampleCategory::Mesh3D,
            order: 26,
            title: "Eccentric Crankshaft & 4th-Axis Rotary Fixture (Carvera Air)",
            badge: "4-Jaw Rotary · Box Stock",
            summary: "Off-axis eccentric crankshaft in 80x40x40mm Epoxy Tooling Board box stock with -X holding stub, Carvera Air 4-jaw rotary chuck + tailstock, Auto (Derived) presets, and Tri-Dexel stub metrology.",
        }),
        asset_kind: SampleAssetKind::Stl,
        default_filename: "29-eccentric-crankshaft.stl",
        load_status_message: "Generating Eccentric Crankshaft & Carvera Air 4th-Axis Rotary Fixture sample…",
        focus_hint: SampleFocusHint::SetupFixtures,
        prefer_tridexel_sim: true,
        show_fixtures: true,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::RotaryBAxisFixture,
        canonical_slug: "rotary-b-axis-fixture",
        aliases: &["29-rotary-b-axis", "rotary-b-axis", "b-axis-rotary"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "rotary-b-axis-fixture",
            category: SampleCategory::Mesh3D,
            order: 27,
            title: "4th-Axis B-Axis Rotary Fixture (Makera Z1, Y-Axis)",
            badge: "B-Axis (Y) · Wax · 5 Ops",
            summary: "Dedicated Y-axis (B-axis) rotary showcase on Makera Z1 in Machinable Wax using Setup.model_transform (+90° Z), Makera Z1 4-jaw rotary fixture + tailstock, 4-sided indexed wrench flats (B0°/90°/180°/270°), and B-word G-code emission.",
        }),
        asset_kind: SampleAssetKind::Stl,
        default_filename: "29-rotary-b-axis-shaft.stl",
        load_status_message: "Generating Makera Z1 Y-Axis (B-Axis) 4th-Axis Rotary Fixture sample…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: true,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::MultiSetupOrientedStock,
        canonical_slug: "multi-setup-oriented-stock",
        aliases: &["28-oriented-stock", "oriented-stock", "multibody-stock"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "multi-setup-oriented-stock",
            category: SampleCategory::Step3D,
            order: 28,
            title: "Multi-Setup Oriented Stock & Body Isolation (Milo v1.5)",
            badge: "2 Setups · Tilted OBB",
            summary: "Two-body STEP assembly isolating Body 0 on Milo v1.5 with independent Op 1 / Op 2 Setup.model_transform, 4°-tilted Setup.stock_transform (auto Tri-Dexel + OBB WCS), and G54 -> G55 carryover.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "28-multibody-oriented-block.step",
        load_status_message: "Generating Multi-Setup Oriented Stock & Body Isolation STEP sample…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: false,
        },
        prefer_tridexel_sim: true,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::Aluminum6063DeepBore,
        canonical_slug: "aluminum-6063-deep-bore",
        aliases: &[
            "26-aluminum-6063-bore",
            "30-auto-presets",
            "6063-deep-bore",
            "6063-bore",
        ],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "aluminum-6063-deep-bore",
            category: SampleCategory::Pure2dSketch,
            order: 29,
            title: "Aluminum 6063-T5 Deep Helical Bore & Bar Trim (Carvera Air)",
            badge: "Pure-2D · 0 Critical Alerts",
            summary: "Pure-2D 20x20x125mm 6063-T5 extrusion bar trim + deep Ø5x20mm helical through-bore with preferred 1FL O-flute, exact + Auto (Derived) presets, inner-arc feed comp, and chip-clear retract.",
        }),
        asset_kind: SampleAssetKind::None,
        default_filename: "30-aluminum-6063-deep-bore.chip.toml",
        load_status_message: "Loaded Aluminum 6063-T5 Deep Helical Bore & Bar Trim (Carvera Air, 1FL O-Flute, Exact + Auto Derived Presets).",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 1,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::TripleHelixOverhang,
        canonical_slug: "triple-helix-overhang",
        aliases: &["31-triple-helix", "triple-helix", "helix-overhang"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "triple-helix-overhang",
            category: SampleCategory::Mesh3D,
            order: 30,
            title: "Triple-Helix Overhang Loft (Indexed 3+1 & Overhang Guard)",
            badge: "Overhang Guard · Tri-Dexel",
            summary: "Ø36x56mm 3-blade twisted overhanging loft + axial shroud undercut machined with avoid_model_overhangs, holder/shank clearance, and cross-angle Indexed 3+1 (0°/120°/240°) Tri-Dexel carryover.",
        }),
        asset_kind: SampleAssetKind::Stl,
        default_filename: "31-triple-helix-loft.stl",
        load_status_message: "Generating Triple-Helix Overhang Loft (Indexed 3+1 & Overhang Guard) STL sample…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: false,
        },
        prefer_tridexel_sim: true,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::ReachMeasureBosses,
        canonical_slug: "reach-measure-bosses",
        aliases: &["31-reach-measure-bosses", "reach-bosses", "measure-bosses"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "reach-measure-bosses",
            category: SampleCategory::Step3D,
            order: 31,
            title: "Reach / Measure Block, Boss Clearing & Imported Stop Fixture",
            badge: "Reach · PlanarFace · STL Stop",
            summary: "Acetal STEP inspection block on Makera Z1 with R1.5 tight corners, 3.5mm narrow slot, deep pocket, ClearOutsideSelectedToStock boss clearing, PlanarFace associative sketch, and imported STL stop block.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "31-reach-measure-bosses.step",
        load_status_message: "Generating Reach / Measure / Boss Clearing & Imported Stop Block STEP sample…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 1,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: true,
        hide_27pt_dots: false,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::YupStlRescue,
        canonical_slug: "yup-stl-rescue",
        aliases: &["yup-stl", "orient-stl-rescue"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "yup-stl-rescue",
            category: SampleCategory::Mesh3D,
            order: 32,
            title: "Y-Up STL Orientation & 1.5x Scale Rescue",
            badge: "Per-Setup Pose · 3D STL",
            summary: "Promotes the Y-Up STL bracket into a 1-click showcase separating project-level uniform 1.5x scale (ModelEntry.transform) from per-setup rigid Y-Up -> Z-Up placement (Setup.model_transform).",
        }),
        asset_kind: SampleAssetKind::Stl,
        default_filename: "16-yup-bracket.stl",
        load_status_message: "Generating Y-Up STL Orientation & 1.5x Scale Rescue sample…",
        focus_hint: SampleFocusHint::Operation {
            op_idx: 0,
            geometry_tab: false,
        },
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::SheetNestingSharedTabs,
        canonical_slug: "sheet-nesting-shared-tabs",
        aliases: &["sheet-nesting", "nested-plywood", "shared-tabs"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "sheet-nesting-shared-tabs",
            category: SampleCategory::Step3D,
            order: 33,
            title: "Nested Plywood Gusset & Rib Sheet (Shared Tabs)",
            badge: "2D Sheet Nest · Shared Tabs",
            summary: "12mm Baltic Birch plywood sheet nesting 2x asymmetric L-gussets + 3x tapered ribs with 0°/180° grain lock, 52.6% utilization, and 7 cyan shared holding-tab bridges.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "sheet_l_gusset.step",
        load_status_message: "Generating Nested Plywood Gusset & Rib Sheet (2D True-Shape Nesting + Shared Tabs) STEP sample…",
        focus_hint: SampleFocusHint::LastOperationPasses,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::MirroredPairBrackets,
        canonical_slug: "mirrored-pair-brackets",
        aliases: &["mirrored-brackets", "lr-brackets", "mirror-pair"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "mirrored-pair-brackets",
            category: SampleCategory::Step3D,
            order: 34,
            title: "Left/Right Mirrored Bracket Pair",
            badge: "YZ Mirror · Shared Bridge",
            summary: "Handed 6061-T6 aluminum mounting bracket mirrored across YZ into an opposite-handed L/R pair with batch pocketing, drilling, and a shared holding bridge across the 7mm spine channel.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "handed_mounting_bracket.step",
        load_status_message: "Generating Left/Right Mirrored Bracket Pair (YZ Mirror + Shared Bridge Tabs) STEP sample…",
        focus_hint: SampleFocusHint::LastOperationPasses,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::BatchRectangularArray,
        canonical_slug: "batch-rectangular-array",
        aliases: &["batch-array", "rectangular-array", "multi-up-batch"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "batch-rectangular-array",
            category: SampleCategory::Step3D,
            order: 35,
            title: "Multi-Up Batch Plate (3×2 Rectangular Array)",
            badge: "3×2 Array · Shared Bridges",
            summary: "Six-up 3×2 batch array of 6061-T6 filleted clamp plates spaced at 7mm cutter channels with Facing, 6x pockets, 12x mounting holes, and 7 shared holding bridges linking rows and columns.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "batch_clamp_plate.step",
        load_status_message: "Generating Multi-Up Batch Plate (3×2 Rectangular Array + Shared Bridges) STEP sample…",
        focus_hint: SampleFocusHint::LastOperationPasses,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::PolarRadialArray,
        canonical_slug: "polar-radial-array",
        aliases: &["polar-array", "radial-lugs", "radial-clamp-lugs"],
        docs_slug: None,
        gallery: Some(SampleGalleryMeta {
            gallery_slug: "polar-radial-array",
            category: SampleCategory::Step3D,
            order: 36,
            title: "Radial Clamp Lugs (6× Polar Array)",
            badge: "6× Polar · Bolt Circle",
            summary: "Six tapered 6061-T6 radial clamp lugs arrayed at 60° increments with automatic rotation around the center datum, Facing, Ø88mm bolt-circle drilling, and tabbed silhouette profiling.",
        }),
        asset_kind: SampleAssetKind::Step,
        default_filename: "radial_clamp_lug.step",
        load_status_message: "Generating Radial Clamp Lugs (6× Polar Array + Bolt Circle) STEP sample…",
        focus_hint: SampleFocusHint::LastOperationPasses,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: true,
    },
    SampleSpec {
        id: SampleId::TutorialFacing,
        canonical_slug: "01-facing",
        aliases: &["facing"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "01-facing-billet.step",
        load_status_message: "Generating Tutorial 01 Facing Billet STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialContour,
        canonical_slug: "02-contour",
        aliases: &["02-2d-contour-tabs", "contour"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "02-contour-plate.step",
        load_status_message: "Generating Tutorial 02 Contour Plate STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialPocket,
        canonical_slug: "03-pocket",
        aliases: &["03-2d-pocket", "pocket"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "03-pocket-block.step",
        load_status_message: "Generating Tutorial 03 Pocket Block STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialDrillBore,
        canonical_slug: "04-drill-bore",
        aliases: &["04-drilling-helical-bore", "drill-bore"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "04-drill-bore-plate.step",
        load_status_message: "Generating Tutorial 04 Drill & Bore Plate STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialAdaptiveRest,
        canonical_slug: "05-adaptive-rest",
        aliases: &["05-adaptive-rest-machining"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "05-adaptive-pocket.step",
        load_status_message: "Generating Tutorial 05 Adaptive & Rest Pocket STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialChamferTrace,
        canonical_slug: "06-chamfer-trace",
        aliases: &["06-chamfer-curve-trace", "chamfer-trace"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "06-chamfer-engrave-block.step",
        load_status_message: "Generating Tutorial 06 Chamfer & Trace Block STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialVCarveMedial,
        canonical_slug: "07-vcarve-medial",
        aliases: &["vcarve-medial"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::None,
        default_filename: "07-vcarve-medial.chip.toml",
        load_status_message: "Generating Tutorial 07 Medial V-Carve project…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialVCarveInlay,
        canonical_slug: "07-vcarve-inlay",
        aliases: &["vcarve-inlay"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::None,
        default_filename: "07-vcarve-inlay.chip.toml",
        load_status_message: "Generating Tutorial 07 V-Carve Inlay project…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::Tutorial3dAdaptiveWaterline,
        canonical_slug: "08-3d-adaptive-waterline",
        aliases: &[],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Stl,
        default_filename: "08-sculpted-dome.stl",
        load_status_message: "Generating Tutorial 08 3D Adaptive & Waterline Dome STL…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::Tutorial3dSurfaceFinishing,
        canonical_slug: "09-3d-surface-finishing",
        aliases: &["09-relief-wave"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Obj,
        default_filename: "09-relief-wave.obj",
        load_status_message: "Generating Tutorial 09 3D Surface Finishing Relief Wave OBJ…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialRotaryAxialParallel,
        canonical_slug: "10-rotary-axial",
        aliases: &[],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Stl,
        default_filename: "10-rotary-shaft.stl",
        load_status_message: "Generating Tutorial 10 Rotary Axial Parallel Shaft STL…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialIndexedStep,
        canonical_slug: "11-indexed-step",
        aliases: &["indexed-step"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "11-indexed-4side-block.step",
        load_status_message: "Generating Tutorial 11 Indexed 4-Side Block STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialRotary4AxisFlowline,
        canonical_slug: "12-simultaneous-4axis",
        aliases: &[],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Stl,
        default_filename: "12-helical-flute-shaft.stl",
        load_status_message: "Generating Tutorial 12 Simultaneous 4-Axis Flowline STL…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: true,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialReloadV2,
        canonical_slug: "14-reload-v2",
        aliases: &["reload-v2", "revision-v2"],
        docs_slug: Some("revision-v2"),
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "14-bracket-v2.step",
        load_status_message: "Generating Tutorial 14 Reload v2 STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialOrientStl,
        canonical_slug: "16-orient-stl",
        aliases: &["16-yup-stl", "orient-stl"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Stl,
        default_filename: "16-yup-bracket.stl",
        load_status_message: "Generating Tutorial 16 Y-Up Bracket STL…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialOrientStep,
        canonical_slug: "16-orient-step",
        aliases: &["16-tilted-step", "orient-step"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "16-tilted-bracket.step",
        load_status_message: "Generating Tutorial 16 Tilted Bracket STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialDeburrBoss,
        canonical_slug: "21-deburr-boss",
        aliases: &["21-sloped-boss-deburr"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "21-sloped-boss.step",
        load_status_message: "Generating Tutorial 21 Sloped Boss Deburr STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
    SampleSpec {
        id: SampleId::TutorialDeburrFlange,
        canonical_slug: "21-deburr-flange",
        aliases: &["21-overhang-flange"],
        docs_slug: None,
        gallery: None,
        asset_kind: SampleAssetKind::Step,
        default_filename: "21-overhang-flange.step",
        load_status_message: "Generating Tutorial 21 Overhang Flange STEP…",
        focus_hint: SampleFocusHint::Default,
        prefer_tridexel_sim: false,
        show_fixtures: false,
        hide_27pt_dots: false,
        auto_generate_and_sim: false,
    },
];

const GALLERY_SAMPLE_COUNT: usize = {
    let mut count = 0usize;
    let mut i = 0usize;
    while i < SAMPLE_CATALOG.len() {
        if SAMPLE_CATALOG[i].gallery.is_some() {
            count += 1;
        }
        i += 1;
    }
    count
};

const GALLERY_CATALOG_ARRAY: [&SampleSpec; GALLERY_SAMPLE_COUNT] = {
    let mut out: [&SampleSpec; GALLERY_SAMPLE_COUNT] = [&SAMPLE_CATALOG[0]; GALLERY_SAMPLE_COUNT];
    let mut out_idx = 0usize;
    let mut i = 0usize;
    while i < SAMPLE_CATALOG.len() {
        if SAMPLE_CATALOG[i].gallery.is_some() {
            out[out_idx] = &SAMPLE_CATALOG[i];
            out_idx += 1;
        }
        i += 1;
    }
    // Insertion sort by gallery display order.
    let mut j = 1usize;
    while j < out.len() {
        let mut k = j;
        while k > 0 {
            let prev_ord = match out[k - 1].gallery {
                Some(g) => g.order,
                None => u16::MAX,
            };
            let cur_ord = match out[k].gallery {
                Some(g) => g.order,
                None => u16::MAX,
            };
            if prev_ord > cur_ord {
                out.swap(k - 1, k);
                k -= 1;
            } else {
                break;
            }
        }
        j += 1;
    }
    out
};

/// Ordered slice of all Welcome Gallery sample entries, derived at compile time from [`SAMPLE_CATALOG`].
pub const GALLERY_CATALOG: &[&SampleSpec] = &GALLERY_CATALOG_ARRAY;

/// Context passed to [`SampleId::build_project`] to construct a seeded [`ProjectDocument`].
pub struct SampleBuildContext<'a> {
    pub doc: Option<&'a CadDocument>,
    pub topo: Option<&'a TopologyGraph>,
    pub asset_path: Option<String>,
    pub sha256_hex: &'a str,
    pub available_tools: &'a [Tool],
    pub empty_project: bool,
}

/// Namespace facade over [`SAMPLE_CATALOG`] for lookup and dispatch.
pub struct SampleCatalog;

impl SampleCatalog {
    pub fn all() -> &'static [SampleSpec] {
        SAMPLE_CATALOG
    }

    /// Returns all Welcome Gallery entries in deterministic display order.
    pub fn gallery_specs() -> &'static [&'static SampleSpec] {
        GALLERY_CATALOG
    }

    /// Returns all canonical slugs registered in [`SAMPLE_CATALOG`] (used dynamically by CLI
    /// `--tutorial` diagnostics with zero hardcoded slug lists).
    pub fn tutorial_slugs() -> Vec<&'static str> {
        SAMPLE_CATALOG.iter().map(|s| s.canonical_slug).collect()
    }

    pub fn spec(id: SampleId) -> &'static SampleSpec {
        SAMPLE_CATALOG
            .iter()
            .find(|s| s.id == id)
            .unwrap_or(&SAMPLE_CATALOG[0])
    }

    /// Resolves a CLI `--tutorial`, `--sample`, or gallery slug (canonical or legacy alias,
    /// case-insensitive) into a [`SampleId`].
    pub fn find_by_slug(raw: &str) -> Option<SampleId> {
        let key = raw.trim().to_ascii_lowercase();
        SAMPLE_CATALOG
            .iter()
            .find(|s| {
                s.canonical_slug.eq_ignore_ascii_case(&key)
                    || s.aliases.iter().any(|a| a.eq_ignore_ascii_case(&key))
            })
            .map(|s| s.id)
    }
}

impl SampleId {
    pub fn spec(self) -> &'static SampleSpec {
        SampleCatalog::spec(self)
    }

    /// Returns the canonical [`SAMPLE_CATALOG`] slug for this sample.
    pub fn canonical_slug(self) -> &'static str {
        self.spec().canonical_slug
    }

    /// Returns the published gallery & docs slug (`docs/samples/<slug>.md`, embedded thumbnail).
    pub fn gallery_slug(self) -> &'static str {
        self.spec().gallery_slug()
    }

    /// Alias for [`Self::gallery_slug`] used by CLI `--sample` and docs parity helpers.
    pub fn cli_slug(self) -> &'static str {
        self.gallery_slug()
    }

    /// Parses a CLI `--sample <SLUG>` identifier (canonical slug or legacy alias) into [`SampleId`].
    pub fn from_cli_slug(raw: &str) -> Result<Self, String> {
        SampleCatalog::find_by_slug(raw).ok_or_else(|| {
            let expected: Vec<&str> = GALLERY_CATALOG
                .iter()
                .map(|s| s.gallery_slug())
                .chain(std::iter::once(SampleId::TutorialReloadV2.gallery_slug()))
                .collect();
            format!(
                "invalid --sample '{}'; expected one of: {}",
                raw.trim(),
                expected.join(", ")
            )
        })
    }

    /// Generates the raw geometry asset bytes for this sample, or `Ok(None)` for pure-2D
    /// procedural samples with no external asset file.
    pub fn generate_asset_bytes(self) -> Result<Option<Vec<u8>>, SampleStepError> {
        match self {
            Self::MachinedPlate => Ok(Some(sample_machined_plate_step()?.into_bytes())),
            Self::MultiFeatureBracket => {
                Ok(Some(sample_multi_feature_bracket_step(false)?.into_bytes()))
            }
            Self::MultiFeatureBracketTilted | Self::TutorialOrientStep => {
                Ok(Some(sample_multi_feature_bracket_step(true)?.into_bytes()))
            }
            Self::CamTortureBlock | Self::AdaptiveRestDemo => {
                Ok(Some(sample_cam_torture_block_step()?.into_bytes()))
            }
            Self::RevisionDemoV1 => Ok(Some(sample_revised_part_pair_step()?.0.into_bytes())),
            Self::TutorialReloadV2 => Ok(Some(sample_revised_part_pair_step()?.1.into_bytes())),
            Self::SculptedMeshDome | Self::Tutorial3dAdaptiveWaterline => {
                Ok(Some(sample_sculpted_dome_stl_bytes()))
            }
            Self::ReliefWaveMesh | Self::Tutorial3dSurfaceFinishing => {
                Ok(Some(sample_relief_wave_obj_text().into_bytes()))
            }
            Self::RotaryIndexedShaft | Self::TutorialRotaryAxialParallel => {
                Ok(Some(sample_rotary_shaft_stl_bytes()))
            }
            Self::RotaryHelicalFlute | Self::TutorialRotary4AxisFlowline => {
                Ok(Some(sample_helical_flute_shaft_stl_bytes()))
            }
            Self::ThreadMillManifold => Ok(Some(sample_threaded_manifold_step()?.into_bytes())),
            Self::TwoSidedViseWorkholding => Ok(Some(sample_two_sided_vise_part_stl_bytes())),
            Self::UndercutAndDeburrBlock => Ok(Some(sample_undercut_deburr_block_step_bytes()?)),
            Self::FeedOptPocket | Self::TutorialAdaptiveRest => {
                Ok(Some(tutorial_adaptive_pocket_step()?.into_bytes()))
            }
            Self::FlipJigSoftJaws | Self::TutorialContour => {
                Ok(Some(tutorial_contour_plate_step()?.into_bytes()))
            }
            Self::CurvedDeburr3D => Ok(Some(sample_curved_deburr_overhang_step_bytes()?)),
            Self::DovetailRailKeyway => Ok(Some(sample_dovetail_rail_keyway_step_bytes()?)),
            Self::Mesh3mfBracket => Ok(Some(sample_sculpted_mount_3mf_bytes())),
            Self::KeepOutClamps => Ok(Some(sample_keepout_clamp_plate_step_bytes()?)),
            Self::IndexedModelBounds => Ok(Some(sample_indexed_4sided_bar_step_bytes()?)),
            Self::FixturePlateDowelFlip => Ok(Some(sample_machined_plate_step()?.into_bytes())),
            Self::RotaryCrankshaftFixture => Ok(Some(sample_eccentric_crankshaft_stl_bytes())),
            Self::RotaryBAxisFixture => Ok(Some(sample_rotary_shaft_stl_bytes())),
            Self::MultiSetupOrientedStock => Ok(Some(sample_multibody_oriented_part_step_bytes()?)),
            Self::TripleHelixOverhang => Ok(Some(sample_triple_helix_loft_stl_bytes())),
            Self::ReachMeasureBosses => Ok(Some(sample_reach_measure_bosses_step_bytes()?)),
            Self::YupStlRescue => Ok(Some(tutorial_yup_bracket_stl_bytes())),
            Self::SheetNestingSharedTabs => Ok(Some(sample_nested_l_gusset_step_bytes()?)),
            Self::MirroredPairBrackets => Ok(Some(sample_handed_mounting_bracket_step_bytes()?)),
            Self::BatchRectangularArray => Ok(Some(sample_batch_clamp_plate_step_bytes()?)),
            Self::PolarRadialArray => Ok(Some(sample_radial_clamp_lug_step_bytes()?)),
            Self::SvgBadgeSign => Ok(Some(sample_svg_badge_bytes())),
            Self::Pure2dRouterPanel => Ok(Some(sample_router_panel_dxf())),
            Self::RotaryWrappedEngraving
            | Self::EngravedNameplate
            | Self::VCarveSignAndInlay
            | Self::Aluminum6063DeepBore
            | Self::TutorialVCarveMedial
            | Self::TutorialVCarveInlay => Ok(None),
            Self::TutorialFacing => Ok(Some(tutorial_facing_billet_step()?.into_bytes())),
            Self::TutorialPocket => Ok(Some(tutorial_pocket_block_step()?.into_bytes())),
            Self::TutorialDrillBore => Ok(Some(tutorial_drill_bore_plate_step()?.into_bytes())),
            Self::TutorialChamferTrace => {
                Ok(Some(tutorial_chamfer_engrave_block_step()?.into_bytes()))
            }
            Self::TutorialIndexedStep => {
                Ok(Some(tutorial_indexed_4side_block_step()?.into_bytes()))
            }
            Self::TutorialOrientStl => Ok(Some(tutorial_yup_bracket_stl_bytes())),
            Self::TutorialDeburrBoss => {
                Ok(Some(sample_sloped_boss_stepped_pocket_step()?.into_bytes()))
            }
            Self::TutorialDeburrFlange => Ok(Some(sample_overhang_flange_step()?.into_bytes())),
        }
    }

    /// Generates any companion workholding fixture model assets (`ModelRole::Fixture`) bundled
    /// with this sample as `(model_id, filename, raw_bytes)` tuples so both GUI (in-memory) and
    /// CLI (`--project-out` sibling files) resolve `FixtureKind::ImportedModel` deterministically.
    pub fn generate_fixture_assets(self) -> Result<Vec<(String, String, Vec<u8>)>, String> {
        match self {
            Self::ReachMeasureBosses => Ok(vec![(
                "fixture_stop_1".to_string(),
                "31-step-stop-fixture.stl".to_string(),
                sample_step_stop_fixture_stl_bytes(),
            )]),
            _ => Ok(Vec::new()),
        }
    }

    /// Builds the seeded [`ProjectDocument`] for this sample using the supplied [`SampleBuildContext`].
    pub fn build_project(self, ctx: &SampleBuildContext<'_>) -> Result<ProjectDocument, String> {
        let is_in_memory = ctx.asset_path.is_none();
        let model_path = || {
            ctx.asset_path.clone().unwrap_or_else(|| {
                format_builtin_sample_uri(self.spec().canonical_slug, self.spec().default_filename)
            })
        };
        let need_doc = || {
            ctx.doc.ok_or_else(|| {
                format!(
                    "sample '{}' requires a loaded CadDocument",
                    self.spec().canonical_slug
                )
            })
        };

        let mut proj = match self {
            Self::MachinedPlate => build_cam_torture_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
            ),
            Self::MultiFeatureBracket | Self::MultiFeatureBracketTilted => {
                build_multi_feature_bracket_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                )
            }
            Self::CamTortureBlock => build_cam_torture_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
            ),
            Self::AdaptiveRestDemo => build_adaptive_rest_demo_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
            ),
            Self::RevisionDemoV1 => {
                let doc = need_doc()?;
                let owned_topo;
                let topo = match ctx.topo {
                    Some(t) => t,
                    None => {
                        owned_topo = TopologyGraph::build(doc);
                        &owned_topo
                    }
                };
                let mut p = build_revision_v1_demo_project(
                    doc,
                    topo,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project
                    && let Some(setup) = p.setups.first_mut()
                {
                    setup.operations.clear();
                }
                p
            }
            Self::SculptedMeshDome => {
                let mut p = build_sculpted_mesh_dome_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                    p.sketches.clear();
                }
                p
            }
            Self::ReliefWaveMesh => {
                let mut p = build_relief_wave_mesh_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                    p.sketches.clear();
                }
                p
            }
            Self::RotaryIndexedShaft => {
                let mut p = build_rotary_shaft_preview_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                    p.sketches.clear();
                }
                p
            }
            Self::RotaryHelicalFlute => {
                let mut p = build_rotary_helical_flute_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                    p.sketches.clear();
                }
                p
            }
            Self::ThreadMillManifold => {
                let mut p = build_thread_mill_manifold_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project
                    && let Some(setup) = p.setups.first_mut()
                {
                    setup.operations.clear();
                }
                p
            }
            Self::TwoSidedViseWorkholding => build_two_sided_vise_workholding_project(
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
            ),
            Self::UndercutAndDeburrBlock => {
                let mut p = build_undercut_deburr_block_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project
                    && let Some(setup) = p.setups.first_mut()
                {
                    setup.operations.clear();
                }
                p
            }
            Self::FeedOptPocket => {
                let mut p = build_feed_opt_pocket_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project
                    && let Some(setup) = p.setups.first_mut()
                {
                    setup.operations.clear();
                }
                p
            }
            Self::FlipJigSoftJaws => build_flip_jig_softjaws_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
            ),
            Self::CurvedDeburr3D => build_curved_deburr_3d_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
            ),
            Self::DovetailRailKeyway => build_dovetail_rail_keyway_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
            ),
            Self::Mesh3mfBracket => {
                let mut p = build_mesh_3mf_bracket_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                    p.sketches.clear();
                }
                p
            }
            Self::KeepOutClamps => build_keepout_clamps_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
            ),
            Self::IndexedModelBounds => build_indexed_model_bounds_project(
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
            ),
            Self::FixturePlateDowelFlip => build_fixture_plate_dowel_flip_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
            ),
            Self::RotaryCrankshaftFixture => {
                let mut p = build_rotary_crankshaft_fixture_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::RotaryBAxisFixture => {
                let mut p = build_rotary_b_axis_fixture_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::MultiSetupOrientedStock => {
                let mut p = build_multi_setup_oriented_stock_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    for s in &mut p.setups {
                        s.operations.clear();
                    }
                }
                p
            }
            Self::Aluminum6063DeepBore => {
                let mut p = build_aluminum_6063_deep_bore_project(ctx.available_tools);
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::TripleHelixOverhang => {
                let mut p = build_triple_helix_overhang_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::ReachMeasureBosses => {
                let mut p = build_reach_measure_bosses_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::YupStlRescue => {
                let mut p =
                    build_yup_stl_rescue_project(model_path(), ctx.sha256_hex, ctx.available_tools);
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::SheetNestingSharedTabs => {
                let mut p = build_sheet_nesting_shared_tabs_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                )?;
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::MirroredPairBrackets => {
                let mut p = build_mirrored_pair_brackets_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                )?;
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::BatchRectangularArray => {
                let mut p = build_batch_rectangular_array_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                )?;
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::PolarRadialArray => {
                let mut p = build_polar_radial_array_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                )?;
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::SvgBadgeSign => {
                let mut p = build_svg_badge_sign_project(Some(model_path()), ctx.available_tools);
                if !ctx.sha256_hex.is_empty()
                    && let Some(sk) = p.sketches.first_mut()
                    && let Some(asset) = sk.source_asset.as_mut()
                {
                    asset.sha256 = ctx.sha256_hex.to_string();
                }
                if ctx.empty_project
                    && let Some(setup) = p.setups.first_mut()
                {
                    setup.operations.clear();
                }
                p
            }
            Self::RotaryWrappedEngraving => {
                let mut p = build_rotary_wrapped_engraving_project(ctx.available_tools);
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::Pure2dRouterPanel => {
                let mut p =
                    build_pure2d_router_panel_demo_project(Some(model_path()), ctx.available_tools);
                if !ctx.sha256_hex.is_empty()
                    && let Some(sk) = p.sketches.first_mut()
                    && let Some(asset) = sk.source_asset.as_mut()
                {
                    asset.sha256 = ctx.sha256_hex.to_string();
                }
                if ctx.empty_project
                    && let Some(setup) = p.setups.first_mut()
                {
                    setup.operations.clear();
                }
                p
            }
            Self::EngravedNameplate => build_engraved_nameplate_demo_project(ctx.available_tools),
            Self::VCarveSignAndInlay => {
                build_vcarve_sign_and_inlay_demo_project(ctx.available_tools)
            }
            Self::TutorialFacing => build_tutorial_facing_project(
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
                ctx.empty_project,
            ),
            Self::TutorialContour => build_tutorial_contour_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
                ctx.empty_project,
            ),
            Self::TutorialPocket => build_tutorial_pocket_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
                ctx.empty_project,
            ),
            Self::TutorialDrillBore => build_tutorial_drill_bore_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
                ctx.empty_project,
            ),
            Self::TutorialAdaptiveRest => build_tutorial_adaptive_rest_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.empty_project,
            ),
            Self::TutorialChamferTrace => build_tutorial_chamfer_trace_project(
                need_doc()?,
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
                ctx.empty_project,
            ),
            Self::TutorialVCarveMedial => {
                build_tutorial_vcarve_inlay_project(ctx.available_tools, true)
            }
            Self::TutorialVCarveInlay => {
                build_tutorial_vcarve_inlay_project(ctx.available_tools, false)
            }
            Self::Tutorial3dAdaptiveWaterline => {
                let mut p = build_tutorial_3d_adaptive_waterline_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                    p.sketches.clear();
                }
                p
            }
            Self::Tutorial3dSurfaceFinishing => {
                let mut p = build_tutorial_3d_surface_finishing_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                    p.sketches.clear();
                }
                p
            }
            Self::TutorialRotaryAxialParallel => {
                let mut p = build_tutorial_rotary_axial_parallel_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                    p.sketches.clear();
                }
                p
            }
            Self::TutorialIndexedStep => {
                let mut p = build_tutorial_indexed_step_multiface_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                }
                p
            }
            Self::TutorialRotary4AxisFlowline => {
                let mut p = build_tutorial_rotary_4axis_flowline_project(
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    p.setups[0].operations.clear();
                    p.sketches.clear();
                }
                p
            }
            Self::TutorialReloadV2 => {
                let doc = need_doc()?;
                let v1_step = sample_revised_part_pair_step()
                    .map_err(|e| e.to_string())?
                    .0;
                let v1_doc = MonstertruckKernel
                    .load_step_bytes(
                        "14-bracket-v1.step",
                        v1_step.as_bytes(),
                        DEFAULT_TESS_CHORD_TOL_MM,
                    )
                    .map_err(|e| e.to_string())?;
                let v1_topo = TopologyGraph::build(&v1_doc);
                let v1_sha = compute_sha256_hex(v1_step.as_bytes());
                let mut p = build_revision_v1_demo_project(
                    &v1_doc,
                    &v1_topo,
                    "14-bracket-v1.step".to_string(),
                    &v1_sha,
                    ctx.available_tools,
                );
                let owned_topo;
                let v2_topo = match ctx.topo {
                    Some(t) => t,
                    None => {
                        owned_topo = TopologyGraph::build(doc);
                        &owned_topo
                    }
                };
                let _ = rebind_project_to_reloaded_cad(
                    &mut p,
                    0,
                    doc,
                    v2_topo,
                    ctx.sha256_hex,
                    Some(model_path()),
                );
                if ctx.empty_project {
                    if let Some(setup) = p.setups.first_mut() {
                        setup.operations.clear();
                    }
                } else {
                    for setup in &mut p.setups {
                        for op in &mut setup.operations {
                            if matches!(op.runtime_status, OperationStatus::NeedsRepick { .. }) {
                                op.suppressed = true;
                            }
                        }
                    }
                }
                p
            }
            Self::TutorialOrientStl => build_tutorial_16_yup_stl_project(
                model_path(),
                ctx.sha256_hex,
                ctx.available_tools,
                !ctx.empty_project,
            ),
            Self::TutorialOrientStep => {
                let mut p = build_tutorial_16_tilted_step_project(
                    need_doc()?,
                    model_path(),
                    ctx.sha256_hex,
                    ctx.available_tools,
                );
                if ctx.empty_project {
                    for s in &mut p.setups {
                        s.operations.clear();
                    }
                }
                p
            }
            Self::TutorialDeburrBoss | Self::TutorialDeburrFlange => {
                let mut p = ProjectDocument::new("Tutorial 21 — 3D Edge Deburring");
                p.models = vec![ModelEntry {
                    id: "model_1".to_string(),
                    path: model_path(),
                    sha256: ctx.sha256_hex.to_string(),
                    role: Default::default(),
                    unit_override: None,
                    transform: ModelTransform::IDENTITY,
                }];
                for t in ctx.available_tools {
                    p.ensure_tool_embedded(t);
                }
                for t in chip_tools::starter_undercut_tools() {
                    p.ensure_tool_embedded(&t);
                }
                p
            }
        };

        if is_in_memory {
            for (model_id, fname, _bytes) in self.generate_fixture_assets()? {
                if let Some(m) = proj.models.iter_mut().find(|m| m.id == model_id) {
                    m.path = format_builtin_sample_uri(self.spec().canonical_slug, &fname);
                }
            }
        }
        Ok(proj)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn sample_catalog_slugs_and_aliases_are_unique_and_roundtrip() {
        let mut seen = BTreeSet::new();
        for spec in SAMPLE_CATALOG {
            assert!(
                seen.insert(spec.canonical_slug.to_ascii_lowercase()),
                "duplicate canonical slug '{}'",
                spec.canonical_slug
            );
            assert_eq!(
                SampleCatalog::find_by_slug(spec.canonical_slug),
                Some(spec.id),
                "canonical slug '{}' did not resolve back to {:?}",
                spec.canonical_slug,
                spec.id
            );
            assert_eq!(
                SampleCatalog::find_by_slug(spec.gallery_slug()),
                Some(spec.id),
                "gallery slug '{}' did not resolve back to {:?}",
                spec.gallery_slug(),
                spec.id
            );
            for alias in spec.aliases {
                assert!(
                    seen.insert(alias.to_ascii_lowercase()),
                    "duplicate alias '{alias}'"
                );
                assert_eq!(
                    SampleCatalog::find_by_slug(alias),
                    Some(spec.id),
                    "alias '{alias}' did not resolve back to {:?}",
                    spec.id
                );
            }
        }

        // Verify gallery entries have unique contiguous order indices and zero slug drift
        let mut seen_gallery_ids = BTreeSet::new();
        for (expected_order, spec) in GALLERY_CATALOG.iter().enumerate() {
            let meta = spec
                .gallery_meta()
                .expect("GALLERY_CATALOG entry must have gallery metadata");
            assert_eq!(
                usize::from(meta.order),
                expected_order,
                "gallery entry '{}' has non-contiguous order {}",
                spec.canonical_slug,
                meta.order
            );
            assert!(
                seen_gallery_ids.insert(spec.canonical_slug),
                "duplicate gallery entry '{}'",
                spec.canonical_slug
            );
            assert_eq!(
                SampleCatalog::find_by_slug(spec.id.canonical_slug()),
                Some(spec.id)
            );
            assert_eq!(
                SampleCatalog::find_by_slug(spec.id.gallery_slug()),
                Some(spec.id)
            );
        }

        // Explicitly verify previously-drifted gallery vs canonical slug pairs resolve identically
        for (canonical, legacy) in [
            ("machined-plate", "sample-plate"),
            ("multi-feature-bracket", "multi-feature"),
            ("multi-feature-bracket-tilted", "tilted-bracket"),
            ("adaptive-rest-demo", "adaptive-rest"),
            ("14-reload-v1", "revision-v1"),
            ("14-reload-v2", "revision-v2"),
        ] {
            let id_canonical = SampleCatalog::find_by_slug(canonical).expect(canonical);
            let id_legacy = SampleCatalog::find_by_slug(legacy).expect(legacy);
            assert_eq!(
                id_canonical, id_legacy,
                "canonical '{canonical}' and legacy '{legacy}' must resolve to the same SampleId"
            );
        }
        assert!(SampleId::from_cli_slug("nonexistent-sample").is_err());
        assert_eq!(SampleCatalog::tutorial_slugs().len(), SAMPLE_CATALOG.len());
    }

    #[test]
    fn reach_measure_bosses_exports_companion_fixture_asset() {
        let assets = SampleId::ReachMeasureBosses
            .generate_fixture_assets()
            .unwrap();
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].0, "fixture_stop_1");
        assert_eq!(assets[0].1, "31-step-stop-fixture.stl");
        assert!(assets[0].2.len() > 84);
    }

    #[test]
    fn every_sample_catalog_asset_and_fixture_roundtrips_via_builtin_uri() {
        use chip_fixtures::{is_valid_builtin_sample_uri, resolve_builtin_sample_asset_bytes};

        for spec in SAMPLE_CATALOG {
            if let Some(expected_bytes) = spec.id.generate_asset_bytes().unwrap() {
                let uri = format_builtin_sample_uri(spec.canonical_slug, spec.default_filename);
                assert!(
                    is_valid_builtin_sample_uri(&uri),
                    "sample '{}' asset URI '{uri}' is missing from chip-fixtures allowlist",
                    spec.canonical_slug
                );
                let resolved = resolve_builtin_sample_asset_bytes(&uri)
                    .unwrap()
                    .expect("registered builtin URI must resolve to bytes");
                assert_eq!(
                    resolved, expected_bytes,
                    "byte mismatch resolving builtin URI '{uri}'"
                );
            }
            for (_model_id, fname, expected_fix_bytes) in spec.id.generate_fixture_assets().unwrap()
            {
                let uri = format_builtin_sample_uri(spec.canonical_slug, &fname);
                assert!(
                    is_valid_builtin_sample_uri(&uri),
                    "sample '{}' companion fixture URI '{uri}' is missing from allowlist",
                    spec.canonical_slug
                );
                let resolved = resolve_builtin_sample_asset_bytes(&uri)
                    .unwrap()
                    .expect("registered companion fixture URI must resolve to bytes");
                assert_eq!(
                    resolved, expected_fix_bytes,
                    "byte mismatch resolving companion fixture URI '{uri}'"
                );
            }
        }
    }
}
