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
    sample_stl_prismatic_25d_stl_bytes, sample_svg_badge_bytes, sample_threaded_manifold_step,
    sample_triple_helix_loft_stl_bytes, sample_two_sided_vise_part_stl_bytes,
    sample_undercut_deburr_block_step_bytes, sample_vertical_wall_bar_step_bytes,
    tutorial_adaptive_pocket_step, tutorial_chamfer_engrave_block_step,
    tutorial_contour_plate_step, tutorial_drill_bore_plate_step, tutorial_facing_billet_step,
    tutorial_indexed_4side_block_step, tutorial_pocket_block_step, tutorial_yup_bracket_stl_bytes,
};
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_project::{
    ModelEntry, ProjectCommand, ProjectDocument, ProjectSession, QueryContext, compute_sha256_hex,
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
    build_stl_prismatic_25d_project, build_svg_badge_sign_project,
    build_thread_mill_manifold_project, build_triple_helix_overhang_project,
    build_tutorial_3d_adaptive_waterline_project, build_tutorial_3d_surface_finishing_project,
    build_tutorial_16_tilted_step_project, build_tutorial_16_yup_stl_project,
    build_tutorial_adaptive_rest_project, build_tutorial_chamfer_trace_project,
    build_tutorial_contour_project, build_tutorial_drill_bore_project,
    build_tutorial_facing_project, build_tutorial_indexed_step_multiface_project,
    build_tutorial_pocket_project, build_tutorial_rotary_4axis_flowline_project,
    build_tutorial_rotary_axial_parallel_project, build_tutorial_vcarve_inlay_project,
    build_two_sided_vise_workholding_project, build_undercut_deburr_block_project,
    build_vcarve_sign_and_inlay_demo_project, build_vertical_wall_bar_rounding_project,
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
    VerticalWallBarRounding,
    StlPrismatic25d,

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

mod specs;

pub use specs::SAMPLE_CATALOG;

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
            Self::VerticalWallBarRounding => Ok(Some(sample_vertical_wall_bar_step_bytes()?)),
            Self::StlPrismatic25d => Ok(Some(sample_stl_prismatic_25d_stl_bytes())),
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
            Self::VerticalWallBarRounding => {
                let mut p = build_vertical_wall_bar_rounding_project(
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
            Self::StlPrismatic25d => {
                let mut p = build_stl_prismatic_25d_project(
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
                let p = build_revision_v1_demo_project(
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
                let mut session = ProjectSession::new(p);
                let mut qctx = QueryContext::empty();
                qctx.primary_cad = Some(doc);
                qctx.reload_topo = Some(v2_topo);
                let _ = session.execute_with_context(
                    ProjectCommand::ReloadModelCad {
                        model_idx: 0,
                        new_sha256: ctx.sha256_hex.to_string(),
                        new_stored_path: Some(model_path()),
                        allow_needs_repick: true,
                        undo_label: None,
                    },
                    &qctx,
                );
                let mut p = session.into_document();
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
mod tests;
