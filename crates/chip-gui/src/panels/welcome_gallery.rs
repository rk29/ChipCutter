//! Welcome / Quick-Start Overlay & Filterable Sample Projects Gallery (`08-ui-viewport.md`).

use std::path::{Path, PathBuf};

use egui::{CornerRadius, Margin, Sense, Stroke, StrokeKind};

use crate::{
    panels::sample_thumbs::{SAMPLE_THUMB_ASPECT_H_OVER_W, SampleThumbCache},
    prefs::UserPreferences,
    theme::ThemeTokens,
    widgets::{
        BadgeTone, IconKind, ModalShell, badge_pill, icon_button, inline_icon, modal_body_height,
        modal_footer, paint_icon, primary_icon_button, search_input, static_card,
    },
};

/// Stable `egui::Id` salt used by the Sample Projects Gallery modal window.
pub const SAMPLE_GALLERY_WINDOW_ID: &str = "chipcutter_sample_gallery_modal";

/// Maximum newly-visible thumbnails decoded per frame to avoid UI hitching while scrolling.
const MAX_THUMBS_DECODED_PER_FRAME: usize = 12;

/// Identifiers for all built-in showcase and workflow demo projects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SampleProjectId {
    CamTortureBlock,
    AdaptiveRest,
    Pure2dPanel,
    EngravedNameplate,
    VCarveSignInlay,
    MultiFeatureBracket,
    Tilted30Bracket,
    CadRevisionV1,
    CadRevisionV2Reload,
    SamplePlate,
    SculptedMeshDome,
    ReliefWaveMesh,
    RotaryIndexedShaft,
    RotaryWrappedEngraving,
    RotaryHelicalFlute,
    ThreadMillManifold,
    TwoSidedViseWorkholding,
    UndercutAndDeburrBlock,
    FeedOptPocket,
    FlipJigSoftJaws,
    CurvedDeburr3D,
    DovetailRailKeyway,
    SvgBadgeSign,
    Mesh3mfBracket,
    KeepOutClamps,
    IndexedModelBounds,
    FixturePlateDowelFlip,
    RotaryCrankshaftFixture,
    RotaryBAxisFixture,
    MultiSetupOrientedStock,
    Aluminum6063DeepBore,
    TripleHelixOverhang,
    ReachMeasureBosses,
    YupStlRescue,
    SheetNestingSharedTabs,
    MirroredPairBrackets,
    BatchRectangularArray,
    PolarRadialArray,
}

impl SampleProjectId {
    /// Canonical CLI `--sample <SLUG>` and `docs/samples/<slug>.md` identifier.
    pub const fn cli_slug(self) -> &'static str {
        match self {
            Self::CamTortureBlock => "cam-torture",
            Self::AdaptiveRest => "adaptive-rest",
            Self::Pure2dPanel => "pure-2d",
            Self::EngravedNameplate => "nameplate",
            Self::VCarveSignInlay => "vcarve",
            Self::MultiFeatureBracket => "multi-feature",
            Self::Tilted30Bracket => "tilted-bracket",
            Self::CadRevisionV1 => "revision-v1",
            Self::CadRevisionV2Reload => "revision-v2",
            Self::SamplePlate => "sample-plate",
            Self::SculptedMeshDome => "mesh-dome",
            Self::ReliefWaveMesh => "mesh-wave",
            Self::RotaryIndexedShaft => "rotary-shaft",
            Self::RotaryWrappedEngraving => "rotary-wrap",
            Self::RotaryHelicalFlute => "rotary-4axis",
            Self::ThreadMillManifold => "thread-mill",
            Self::TwoSidedViseWorkholding => "two-sided-vise",
            Self::UndercutAndDeburrBlock => "undercut-deburr",
            Self::FeedOptPocket => "feed-opt-pocket",
            Self::FlipJigSoftJaws => "flip-jig-softjaws",
            Self::CurvedDeburr3D => "curved-deburr-3d",
            Self::DovetailRailKeyway => "dovetail-rail-keyway",
            Self::SvgBadgeSign => "svg-badge",
            Self::Mesh3mfBracket => "mesh-3mf-bracket",
            Self::KeepOutClamps => "keepout-clamps",
            Self::IndexedModelBounds => "indexed-model-bounds",
            Self::FixturePlateDowelFlip => "fixture-plate-dowel-flip",
            Self::RotaryCrankshaftFixture => "rotary-crankshaft-fixture",
            Self::RotaryBAxisFixture => "rotary-b-axis-fixture",
            Self::MultiSetupOrientedStock => "multi-setup-oriented-stock",
            Self::Aluminum6063DeepBore => "aluminum-6063-deep-bore",
            Self::TripleHelixOverhang => "triple-helix-overhang",
            Self::ReachMeasureBosses => "reach-measure-bosses",
            Self::YupStlRescue => "yup-stl-rescue",
            Self::SheetNestingSharedTabs => "sheet-nesting-shared-tabs",
            Self::MirroredPairBrackets => "mirrored-pair-brackets",
            Self::BatchRectangularArray => "batch-rectangular-array",
            Self::PolarRadialArray => "polar-radial-array",
        }
    }

    /// Parse a CLI `--sample <SLUG>` identifier into a built-in [`SampleProjectId`].
    pub fn from_cli_slug(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cam-torture" | "torture" => Ok(Self::CamTortureBlock),
            "adaptive-rest" | "adaptive" => Ok(Self::AdaptiveRest),
            "pure-2d" | "pure2d" | "panel" => Ok(Self::Pure2dPanel),
            "nameplate" | "engraved-nameplate" => Ok(Self::EngravedNameplate),
            "vcarve" | "vcarve-sign" => Ok(Self::VCarveSignInlay),
            "multi-feature" | "bracket" => Ok(Self::MultiFeatureBracket),
            "tilted-bracket" | "tilted" => Ok(Self::Tilted30Bracket),
            "revision-v1" => Ok(Self::CadRevisionV1),
            "revision-v2" => Ok(Self::CadRevisionV2Reload),
            "sample-plate" | "plate" => Ok(Self::SamplePlate),
            "mesh-dome" | "sculpted-dome" | "dome" => Ok(Self::SculptedMeshDome),
            "mesh-wave" | "relief-wave" | "wave" => Ok(Self::ReliefWaveMesh),
            "rotary-shaft" | "rotary" | "4th-axis" => Ok(Self::RotaryIndexedShaft),
            "rotary-wrap" | "wrap-cylinder" | "wrapped-engraving" => {
                Ok(Self::RotaryWrappedEngraving)
            }
            "rotary-4axis" | "helical-flute" | "4axis-sim" => Ok(Self::RotaryHelicalFlute),
            "thread-mill" | "thread-milling" | "threaded-manifold" => Ok(Self::ThreadMillManifold),
            "two-sided-vise" | "two-sided" | "workholding" | "soft-jaws" => {
                Ok(Self::TwoSidedViseWorkholding)
            }
            "undercut-deburr" | "undercut-block" | "undercut" | "deburr3d" => {
                Ok(Self::UndercutAndDeburrBlock)
            }
            "feed-opt-pocket" | "feed-opt" => Ok(Self::FeedOptPocket),
            "flip-jig-softjaws" | "flip-jig" => Ok(Self::FlipJigSoftJaws),
            "curved-deburr-3d" | "curved-deburr" => Ok(Self::CurvedDeburr3D),
            "dovetail-rail-keyway" | "dovetail-rail" => Ok(Self::DovetailRailKeyway),
            "svg-badge" | "svg-badge-sign" => Ok(Self::SvgBadgeSign),
            "mesh-3mf-bracket" | "mesh-3mf" | "3mf-bracket" => Ok(Self::Mesh3mfBracket),
            "keepout-clamps" | "keepout" | "avoid-clamps" => Ok(Self::KeepOutClamps),
            "indexed-model-bounds" | "model-bounds" | "indexed-bar" => Ok(Self::IndexedModelBounds),
            "fixture-plate-dowel-flip" | "fixture-plate" | "plate-flip" => {
                Ok(Self::FixturePlateDowelFlip)
            }
            "rotary-crankshaft-fixture" | "crankshaft-rotary" | "crankshaft" => {
                Ok(Self::RotaryCrankshaftFixture)
            }
            "rotary-b-axis-fixture" | "rotary-b-axis" | "b-axis-rotary" => {
                Ok(Self::RotaryBAxisFixture)
            }
            "multi-setup-oriented-stock" | "oriented-stock" | "multibody-stock" => {
                Ok(Self::MultiSetupOrientedStock)
            }
            "aluminum-6063-deep-bore" | "6063-deep-bore" | "6063-bore" => {
                Ok(Self::Aluminum6063DeepBore)
            }
            "triple-helix-overhang" | "triple-helix" | "helix-overhang" => {
                Ok(Self::TripleHelixOverhang)
            }
            "reach-measure-bosses" | "reach-bosses" | "measure-bosses" => {
                Ok(Self::ReachMeasureBosses)
            }
            "yup-stl-rescue" | "yup-stl" | "orient-stl-rescue" => Ok(Self::YupStlRescue),
            "sheet-nesting-shared-tabs" | "sheet-nesting" | "nested-plywood" | "shared-tabs" => {
                Ok(Self::SheetNestingSharedTabs)
            }
            "mirrored-pair-brackets" | "mirrored-brackets" | "lr-brackets" | "mirror-pair" => {
                Ok(Self::MirroredPairBrackets)
            }
            "batch-rectangular-array" | "batch-array" | "rectangular-array" | "multi-up-batch" => {
                Ok(Self::BatchRectangularArray)
            }
            "polar-radial-array" | "polar-array" | "radial-lugs" | "radial-clamp-lugs" => {
                Ok(Self::PolarRadialArray)
            }
            other => Err(format!(
                "invalid --sample '{other}'; expected one of: cam-torture, adaptive-rest, pure-2d, nameplate, vcarve, multi-feature, tilted-bracket, revision-v1, revision-v2, sample-plate, mesh-dome, mesh-wave, rotary-shaft, rotary-wrap, rotary-4axis, thread-mill, two-sided-vise, undercut-deburr, feed-opt-pocket, flip-jig-softjaws, curved-deburr-3d, dovetail-rail-keyway, svg-badge, mesh-3mf-bracket, keepout-clamps, indexed-model-bounds, fixture-plate-dowel-flip, rotary-crankshaft-fixture, rotary-b-axis-fixture, multi-setup-oriented-stock, aluminum-6063-deep-bore, triple-helix-overhang, reach-measure-bosses, yup-stl-rescue, sheet-nesting-shared-tabs, mirrored-pair-brackets, batch-rectangular-array, polar-radial-array"
            )),
        }
    }
}

/// Filter categories in the Sample Projects Gallery modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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

/// Rich catalog metadata for a single built-in Sample Project card.
pub struct SampleCardSpec {
    pub id: SampleProjectId,
    pub category: SampleCategory,
    pub icon: IconKind,
    pub title: &'static str,
    pub badge: &'static str,
    pub summary: &'static str,
}

pub const SAMPLE_CATALOG: &[SampleCardSpec] = &[
    SampleCardSpec {
        id: SampleProjectId::CamTortureBlock,
        category: SampleCategory::Step3D,
        icon: IconKind::StepModel,
        title: "CAM Torture Block (8 Operations)",
        badge: "3D STEP · G54",
        summary: "Machined B-Rep block exercising Facing, Pocket + Island, Open Shoulder, Helical Bore, 4x Peck Drills, Profile + Tabs, and 45° Bevel Chamfer.",
    },
    SampleCardSpec {
        id: SampleProjectId::AdaptiveRest,
        category: SampleCategory::Step3D,
        icon: IconKind::Adaptive2D,
        title: "2D Adaptive Clearing + Rest Machining",
        badge: "Trochoidal · Rest DAG",
        summary: "High-speed constant-engagement Ø10mm Adaptive roughing followed by Ø4mm Rest Pocket & Rest Contour corner cleanup.",
    },
    SampleCardSpec {
        id: SampleProjectId::VCarveSignInlay,
        category: SampleCategory::VCarveTypography,
        icon: IconKind::VCarve,
        title: "V-Carve Sign & Mated Male V-Inlay",
        badge: "Two-Stage T1+T8 · G54/G55",
        summary: "Hardwood plaque with Ø6mm Flat Endmill Stage 1 pocket clearing + 60° V-Bit Stage 2 bevels/corners and mirrored Male V-Inlay plug.",
    },
    SampleCardSpec {
        id: SampleProjectId::EngravedNameplate,
        category: SampleCategory::VCarveTypography,
        icon: IconKind::Sketch2D,
        title: "Engraved Nameplate (TrueType + Hershey)",
        badge: "Typography · Bolt Circle",
        summary: "Parametric R10 filleted plate with 6x Bolt Circle, TrueType outline lettering with counter-islands, and 1-pass Hershey serial engraving.",
    },
    SampleCardSpec {
        id: SampleProjectId::Pure2dPanel,
        category: SampleCategory::Pure2dSketch,
        icon: IconKind::VectorImport,
        title: "Pure-2D CNC Router Front Panel (.dxf)",
        badge: "Zero-STEP · DXF",
        summary: "Sheet-stock front panel imported directly from AutoCAD DXF with connector cutouts, mounting holes, and outer perimeter tabs.",
    },
    SampleCardSpec {
        id: SampleProjectId::MultiFeatureBracket,
        category: SampleCategory::Step3D,
        icon: IconKind::Pocket2D,
        title: "Prismatic Multi-Feature Bracket",
        badge: "3D STEP · G54",
        summary: "Clean starter 3D STEP bracket demonstrating planar face pocketing, through-hole drilling, and outer contour profiling.",
    },
    SampleCardSpec {
        id: SampleProjectId::Tilted30Bracket,
        category: SampleCategory::Step3D,
        icon: IconKind::OrthoCube,
        title: "30°-Tilted WCS Alignment Bracket",
        badge: "Tilted SE(3) WCS",
        summary: "Demonstrates aligning Setup WCS +Z/+X directly onto a 30°-tilted STEP solid face with tight rotated 27-point stock bounds.",
    },
    SampleCardSpec {
        id: SampleProjectId::CadRevisionV1,
        category: SampleCategory::Step3D,
        icon: IconKind::Reload,
        title: "Associative CAD Revision Reload (v1 -> v2)",
        badge: "Associative B-Rep",
        summary: "Loads Revision v1; use 'Reload Rev v2' here or in Command Palette to watch fuzzy feature re-binding and orphan detection.",
    },
    SampleCardSpec {
        id: SampleProjectId::SamplePlate,
        category: SampleCategory::Step3D,
        icon: IconKind::StepModel,
        title: "CNC Mounting Plate (Blank STEP Sandbox)",
        badge: "Unseeded 3D STEP",
        summary: "Clean unseeded machined STEP mounting plate for practicing interactive 3D face, loop, and hole picking from scratch.",
    },
    SampleCardSpec {
        id: SampleProjectId::SculptedMeshDome,
        category: SampleCategory::Mesh3D,
        icon: IconKind::StepModel,
        title: "Sculpted Dome (Watertight STL Mesh)",
        badge: "3D STL · 3 Ops",
        summary: "R25mm hemisphere seated on a 70×70×8mm pedestal with 3D Adaptive Roughing, 3D Waterline Semi-Finish, and Ø3mm 3D Pencil Fillet Cleanup.",
    },
    SampleCardSpec {
        id: SampleProjectId::ReliefWaveMesh,
        category: SampleCategory::Mesh3D,
        icon: IconKind::Facing,
        title: "Relief Wave (OBJ Mesh Finishing)",
        badge: "3D OBJ · 3 Ops",
        summary: "80×60×15mm sculpted wave relief showcasing 3D Adaptive Roughing, 45° 3D Parallel Raster Finishing, and 3D Constant-Scallop Finishing.",
    },
    SampleCardSpec {
        id: SampleProjectId::RotaryIndexedShaft,
        category: SampleCategory::Mesh3D,
        icon: IconKind::OrthoCube,
        title: "Rotary Indexed Shaft (4th-Axis A)",
        badge: "4th-Axis · 5 Ops",
        summary: "Ø40×80mm shaft with continuous Z+X+A spiral surfacing over a collar & 3-lobe cam plus 4-sided Indexed 3+1 wrenching flats (0°/90°/180°/270°).",
    },
    SampleCardSpec {
        id: SampleProjectId::RotaryWrappedEngraving,
        category: SampleCategory::VCarveTypography,
        icon: IconKind::VCarve,
        title: "Wrapped Rotary Engraving (Z+X+A)",
        badge: "Wrap 2D · 2 Ops",
        summary: "Wraps bold TrueType 'CHIP' V-Carving and a rounded circumferential flute onto a Ø40×80mm cylinder for 4-axis G93 or swapped-axis GRBL rotaries.",
    },
    SampleCardSpec {
        id: SampleProjectId::RotaryHelicalFlute,
        category: SampleCategory::Mesh3D,
        icon: IconKind::OrthoCube,
        title: "Simultaneous 4-Axis Helical Flute",
        badge: "X+Y+Z+A · 2 Ops",
        summary: "Ø40×80mm 3-start helical flute shaft machined with simultaneous X+Y+Z+A off-centerline auto-tilted roughing and finishing (G93).",
    },
    SampleCardSpec {
        id: SampleProjectId::ThreadMillManifold,
        category: SampleCategory::Step3D,
        icon: IconKind::ThreadMill,
        title: "Threaded Manifold Block (Helical Thread Milling)",
        badge: "Thread Mill · 6 Ops",
        summary: "80×60×20mm aluminum manifold with facing, boss deck clearing, helical pilot boring, internal M8×1.25 & 1/4-20 UNC threads, and external M12×1.75 boss threading.",
    },
    SampleCardSpec {
        id: SampleProjectId::TwoSidedViseWorkholding,
        category: SampleCategory::Mesh3D,
        icon: IconKind::OrthoCube,
        title: "Two-Sided Vise & Soft-Jaw Bracket (G54 -> G55)",
        badge: "Workholding · Carryover",
        summary: "Two-sided aluminum bracket showcasing Setup 1 vise + parallels + toe clamps with automatic rapid-lift avoidance and Setup 2 180° flip Tri-Dexel stock carryover in soft jaws.",
    },
    SampleCardSpec {
        id: SampleProjectId::UndercutAndDeburrBlock,
        category: SampleCategory::Step3D,
        icon: IconKind::Dovetail,
        title: "Undercut & 3D Deburr Block (T-Slot, Dovetail, Lollipop)",
        badge: "Undercut · Tri-Dexel · 6 Ops",
        summary: "100×80×28mm aluminum block exercising Facing, Pre-Slot Throats, DIN 650 M8 T-Slot, 60° Dovetail guideway, Lollipop 3D overhang undercut, and 3D Edge Deburr & Back-Chamfer.",
    },
    SampleCardSpec {
        id: SampleProjectId::FeedOptPocket,
        category: SampleCategory::Step3D,
        icon: IconKind::Adaptive2D,
        title: "Feed-Optimized Adaptive Pocket (Engagement Telemetry)",
        badge: "Feed-Opt · Corners & Arcs",
        summary: "Sharp-corner island pocket with Engagement-Aware Feed Optimization (corner lookahead deceleration, internal-arc scaling, and radial chip-thinning boost).",
    },
    SampleCardSpec {
        id: SampleProjectId::FlipJigSoftJaws,
        category: SampleCategory::Step3D,
        icon: IconKind::OrthoCube,
        title: "Flip-Jig Dowel Pins & Auto Soft-Jaw Setup (G54–G56)",
        badge: "Spoilboard · 3 Setups",
        summary: "Contour plate on a Spoilboard with Flip-Jig TwoOnAxis registration pins + poka-yoke offset, Setup 2 180° flip carryover, and Setup 3 generated Auto Soft-Jaw machining.",
    },
    SampleCardSpec {
        id: SampleProjectId::CurvedDeburr3D,
        category: SampleCategory::Step3D,
        icon: IconKind::Deburr3D,
        title: "3D Curved Arch & Underside Deburring (3 Cutters)",
        badge: "Deburr3D · Tri-Dexel",
        summary: "Non-planar curved arch & overhang part exercising Deburr3D across ChamferMill (FlatBvh inside-corner wall trimming), BallEndmill, and Lollipop underside back-chamfering.",
    },
    SampleCardSpec {
        id: SampleProjectId::DovetailRailKeyway,
        category: SampleCategory::Step3D,
        icon: IconKind::Dovetail,
        title: "External 60° Dovetail Rail & Blind Entry-Bore Keyway",
        badge: "ExternalRail · EntryBore",
        summary: "90×50×22mm slide block sequencing Facing, Ø8mm Entry Bore, blind Keyway via EntryBoreCenter, and dual-flank External 60° Dovetail Rail milling in Tri-Dexel mode.",
    },
    SampleCardSpec {
        id: SampleProjectId::SvgBadgeSign,
        category: SampleCategory::Pure2dSketch,
        icon: IconKind::VectorImport,
        title: "Pure-2D SVG Badge Sign (96 DPI Bézier Biarcs)",
        badge: "Zero-STEP · SVG · G2/G3",
        summary: "Pure-2D badge imported directly from 96 DPI cubic Bézier SVG with nested counter-islands, annular Pocket, V-Carve accents, and outer Contour + Tabs emitting true G2/G3 arcs.",
    },
    SampleCardSpec {
        id: SampleProjectId::Mesh3mfBracket,
        category: SampleCategory::Mesh3D,
        icon: IconKind::StepModel,
        title: "Sculpted Mount Bracket (Unit-Aware 3MF Mesh)",
        badge: "3D 3MF · 2 Ops",
        summary: "80×56×20mm watertight millimeter .3mf sculpted mounting bracket machined with 3D Adaptive Roughing and 3D Constant-Scallop Finishing.",
    },
    SampleCardSpec {
        id: SampleProjectId::KeepOutClamps,
        category: SampleCategory::Step3D,
        icon: IconKind::OrthoCube,
        title: "Clamp & Boss Keep-Out Plate (Avoid / Keep-Out Regions)",
        badge: "Shared Avoid · 4 Ops",
        summary: "100×70×18mm filleted plate on MDF spoilboard with two overhanging toe clamps and a sketched central boss bundled into a Shared Keep-Out region across Facing, 3D Adaptive (Model Bounds), 3D Parallel, plus Avoid-All-Fixtures Contour.",
    },
    SampleCardSpec {
        id: SampleProjectId::IndexedModelBounds,
        category: SampleCategory::Step3D,
        icon: IconKind::OrthoCube,
        title: "Indexed 4-Sided Bar (Model Bounds & Auto-Rotate 3+1)",
        badge: "3+1 Indexed · Center-Z",
        summary: "70×30×30mm 4-sided sculpted STEP bar in Fixed-Box Center-Z stock on the A-axis, showcasing Model Bounds signed per-side offsets and automatic viewport rotation across 0°/90°/180°/270°.",
    },
    SampleCardSpec {
        id: SampleProjectId::FixturePlateDowelFlip,
        category: SampleCategory::Step3D,
        icon: IconKind::OrthoCube,
        title: "Modular Fixture Plate & Dowel-Pin Flip (SMW 20mm)",
        badge: "3 Setups · Probed WCS",
        summary: "Rough-stock 3-setup dowel flip workflow: Vise Dowel-Prep at exact N×20mm pitch -> SMW 20mm Modular Plate Op 1 (probed Pin 1 WCS @ Plate Top, localized facing, perimeter tabs) -> 180° Flipped Plate Op 2 carryover.",
    },
    SampleCardSpec {
        id: SampleProjectId::RotaryCrankshaftFixture,
        category: SampleCategory::Mesh3D,
        icon: IconKind::OrthoCube,
        title: "Eccentric Crankshaft & 4th-Axis Rotary Fixture (Carvera Air)",
        badge: "4-Jaw Rotary · Box Stock",
        summary: "Off-axis eccentric crankshaft in 80x40x40mm Epoxy Tooling Board box stock with -X holding stub, Carvera Air 4-jaw rotary chuck + tailstock, Auto (Derived) presets, and Tri-Dexel stub metrology.",
    },
    SampleCardSpec {
        id: SampleProjectId::RotaryBAxisFixture,
        category: SampleCategory::Mesh3D,
        icon: IconKind::OrthoCube,
        title: "4th-Axis B-Axis Rotary Fixture (Makera Z1, Y-Axis)",
        badge: "B-Axis (Y) · Wax · 5 Ops",
        summary: "Dedicated Y-axis (B-axis) rotary showcase on Makera Z1 in Machinable Wax using Setup.model_transform (+90° Z), Makera Z1 4-jaw rotary fixture + tailstock, 4-sided indexed wrench flats (B0°/90°/180°/270°), and B-word G-code emission.",
    },
    SampleCardSpec {
        id: SampleProjectId::MultiSetupOrientedStock,
        category: SampleCategory::Step3D,
        icon: IconKind::StepModel,
        title: "Multi-Setup Oriented Stock & Body Isolation (Milo v1.5)",
        badge: "2 Setups · Tilted OBB",
        summary: "Two-body STEP assembly isolating Body 0 on Milo v1.5 with independent Op 1 / Op 2 Setup.model_transform, 4°-tilted Setup.stock_transform (auto Tri-Dexel + OBB WCS), and G54 -> G55 carryover.",
    },
    SampleCardSpec {
        id: SampleProjectId::Aluminum6063DeepBore,
        category: SampleCategory::Pure2dSketch,
        icon: IconKind::DrillBore,
        title: "Aluminum 6063-T5 Deep Helical Bore & Bar Trim (Carvera Air)",
        badge: "Pure-2D · 0 Critical Alerts",
        summary: "Pure-2D 20x20x125mm 6063-T5 extrusion bar trim + deep Ø5x20mm helical through-bore with preferred 1FL O-flute, exact + Auto (Derived) presets, inner-arc feed comp, and chip-clear retract.",
    },
    SampleCardSpec {
        id: SampleProjectId::TripleHelixOverhang,
        category: SampleCategory::Mesh3D,
        icon: IconKind::OrthoCube,
        title: "Triple-Helix Overhang Loft (Indexed 3+1 & Overhang Guard)",
        badge: "Overhang Guard · Tri-Dexel",
        summary: "Ø36x56mm 3-blade twisted overhanging loft + axial shroud undercut machined with avoid_model_overhangs, holder/shank clearance, and cross-angle Indexed 3+1 (0°/120°/240°) Tri-Dexel carryover.",
    },
    SampleCardSpec {
        id: SampleProjectId::ReachMeasureBosses,
        category: SampleCategory::Step3D,
        icon: IconKind::Pocket2D,
        title: "Reach / Measure Block, Boss Clearing & Imported Stop Fixture",
        badge: "Reach · PlanarFace · STL Stop",
        summary: "Acetal STEP inspection block on Makera Z1 with R1.5 tight corners, 3.5mm narrow slot, deep pocket, ClearOutsideSelectedToStock boss clearing, PlanarFace associative sketch, and imported STL stop block.",
    },
    SampleCardSpec {
        id: SampleProjectId::YupStlRescue,
        category: SampleCategory::Mesh3D,
        icon: IconKind::StepModel,
        title: "Y-Up STL Orientation & 1.5x Scale Rescue",
        badge: "Per-Setup Pose · 3D STL",
        summary: "Promotes the Y-Up STL bracket into a 1-click showcase separating project-level uniform 1.5x scale (ModelEntry.transform) from per-setup rigid Y-Up -> Z-Up placement (Setup.model_transform).",
    },
    SampleCardSpec {
        id: SampleProjectId::SheetNestingSharedTabs,
        category: SampleCategory::Step3D,
        icon: IconKind::StepModel,
        title: "Nested Plywood Gusset & Rib Sheet (Shared Tabs)",
        badge: "2D Sheet Nest · Shared Tabs",
        summary: "12mm Baltic Birch plywood sheet nesting 2x asymmetric L-gussets + 3x tapered ribs with 0°/180° grain lock, 52.6% utilization, and 7 cyan shared holding-tab bridges.",
    },
    SampleCardSpec {
        id: SampleProjectId::MirroredPairBrackets,
        category: SampleCategory::Step3D,
        icon: IconKind::StepModel,
        title: "Left/Right Mirrored Bracket Pair",
        badge: "YZ Mirror · Shared Bridge",
        summary: "Handed 6061-T6 aluminum mounting bracket mirrored across YZ into an opposite-handed L/R pair with batch pocketing, drilling, and a shared holding bridge across the 7mm spine channel.",
    },
    SampleCardSpec {
        id: SampleProjectId::BatchRectangularArray,
        category: SampleCategory::Step3D,
        icon: IconKind::StepModel,
        title: "Multi-Up Batch Plate (3×2 Rectangular Array)",
        badge: "3×2 Array · Shared Bridges",
        summary: "Six-up 3×2 batch array of 6061-T6 filleted clamp plates spaced at 7mm cutter channels with Facing, 6x pockets, 12x mounting holes, and 7 shared holding bridges linking rows and columns.",
    },
    SampleCardSpec {
        id: SampleProjectId::PolarRadialArray,
        category: SampleCategory::Step3D,
        icon: IconKind::StepModel,
        title: "Radial Clamp Lugs (6× Polar Array)",
        badge: "6× Polar · Bolt Circle",
        summary: "Six tapered 6061-T6 radial clamp lugs arrayed at 60° increments with automatic rotation around the center datum, Facing, Ø88mm bolt-circle drilling, and tabbed silhouette profiling.",
    },
];

/// Stable `egui::Id` salt for the embedded main-window Welcome View container.
pub const WELCOME_VIEW_ID: &str = "chipcutter_welcome_view";

/// High-level action emitted by either the embedded Welcome View or the Sample Projects Gallery.
#[derive(Debug, Clone)]
pub enum WelcomeGalleryAction {
    NewProject,
    OpenProjectDialog,
    OpenGCodeBackplot,
    ImportStepDialog,
    ImportMeshDialog,
    ImportVectorDialog,
    StartPure2dSketchJob,
    OpenSampleGallery,
    LoadSample(SampleProjectId),
    OpenRecentPath(PathBuf),
    ClearRecentFiles,
}

#[derive(Debug, Default)]
pub struct SampleGalleryModalState {
    pub open: bool,
    pub category: SampleCategory,
    pub search_query: String,
    pub thumbs: SampleThumbCache,
}

/// Renders the embedded **Welcome View** directly inside the main window's central panel
/// whenever zero project tabs are open (`tabs.is_empty()`).
pub fn show_welcome_view(
    ui: &mut egui::Ui,
    prefs: &mut UserPreferences,
) -> Option<WelcomeGalleryAction> {
    let mut action = None;
    let tok = ThemeTokens::for_theme(prefs.theme);

    let avail_w = ui.available_width().max(320.0);
    let content_w = (avail_w - 48.0).clamp(320.0, 860.0);
    let side_pad = ((avail_w - content_w) * 0.5).max(16.0);

    egui::ScrollArea::vertical()
        .id_salt(WELCOME_VIEW_ID)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(18.0);
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(side_pad.round() as i8, 0))
                .show(ui, |ui| {
                    ui.set_width(content_w);
                    ui.vertical(|ui| {
                        // Header row
                        ui.horizontal(|ui| {
                            inline_icon(ui, IconKind::Sparkles, tok.accent, 18.0);
                            ui.heading("Welcome to ChipCutter");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    badge_pill(
                                        ui,
                                        &format!("v{}", crate::panels::about::APP_VERSION),
                                        BadgeTone::Accent,
                                    );
                                },
                            );
                        });
                        ui.label(
                            egui::RichText::new(
                                "2.5D Milling, Routing, & 3D V-Carve CAM - Offline STEP, DXF/SVG, Parametric Sketches, Stock Sim & Post",
                            )
                            .color(tok.text_muted),
                        );
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(10.0);

                        // Responsive two-column content with fixed computed column widths
                        // (no available_width() feedback loop).
                        let col_gap = 12.0_f32;
                        let col_w = ((content_w - col_gap) * 0.5).floor().max(240.0);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;

                            // Left column: Start / Open actions
                            ui.allocate_ui_with_layout(
                                egui::vec2(col_w, 0.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_width(col_w);
                                    static_card(ui, Some("Start or Open a Job"), |ui| {
                                        ui.spacing_mut().item_spacing.y = 6.0;
                                        if welcome_action_row(
                                            ui,
                                            IconKind::Plus,
                                            "New Blank Project",
                                            "Create a fresh CAM project tab with your default machine settings (Ctrl+T)",
                                        ) {
                                            action = Some(WelcomeGalleryAction::NewProject);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::FolderOpen,
                                            "Open Project or Portable Bundle...",
                                            "Load an existing .chip.toml manifest or self-contained .chipz archive (Ctrl+O)",
                                        ) {
                                            action = Some(WelcomeGalleryAction::OpenProjectDialog);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::StepModel,
                                            "Import 3D STEP Solid...",
                                            "Load an ISO 10303-21 (.step / .stp) CAD part and initialize Stock & G54 WCS",
                                        ) {
                                            action = Some(WelcomeGalleryAction::ImportStepDialog);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::StepModel,
                                            "Import 3D Mesh (STL / OBJ / 3MF)...",
                                            "Preview physical size & units on sculpted .stl, .obj, or .3mf triangle meshes",
                                        ) {
                                            action = Some(WelcomeGalleryAction::ImportMeshDialog);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::VectorImport,
                                            "Import 2D DXF / SVG Artwork...",
                                            "Preview physical scale, heal micro-gaps, and create a Pure-2D router/laser/engraving job",
                                        ) {
                                            action = Some(WelcomeGalleryAction::ImportVectorDialog);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::Sketch2D,
                                            "New Pure-2D Parametric Sketch",
                                            "Start on blank sheet stock with interactive Rectangles, Slots, Bolt Circles & CAM Text",
                                        ) {
                                            action = Some(WelcomeGalleryAction::StartPure2dSketchJob);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::Play,
                                            "Backplot / Verify G-Code...",
                                            "Open an external .nc/.ngc/.tap/.gcode file in isolated Tri-Dexel crash & gouge backplot mode",
                                        ) {
                                            action = Some(WelcomeGalleryAction::OpenGCodeBackplot);
                                        }
                                        let sample_count_subtitle = format!(
                                            "Explore {} ready-to-machine 3D STEP, Undercut, Mesh, 4th-Axis, Thread Mill, Pure-2D, and V-Inlay demos",
                                            SAMPLE_CATALOG.len()
                                        );
                                        if welcome_action_row(
                                            ui,
                                            IconKind::Sparkles,
                                            "Browse Sample Projects Gallery...",
                                            &sample_count_subtitle,
                                        ) {
                                            action = Some(WelcomeGalleryAction::OpenSampleGallery);
                                        }
                                    });
                                },
                            );

                            // Right column: Recent Projects + Featured Samples
                            ui.allocate_ui_with_layout(
                                egui::vec2(col_w, 0.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_width(col_w);
                                    static_card(ui, Some("Recent Projects"), |ui| {
                                        if prefs.recent_files.is_empty() {
                                            ui.weak("No recent projects opened yet.");
                                        } else {
                                            let mut clicked_recent: Option<PathBuf> = None;
                                            egui::ScrollArea::vertical()
                                                .id_salt("welcome_recent_scroll")
                                                .max_height(180.0)
                                                .show(ui, |ui| {
                                                    for p in &prefs.recent_files {
                                                        let exists = p.exists();
                                                        let fname = p
                                                            .file_name()
                                                            .and_then(|s| s.to_str())
                                                            .unwrap_or("project");
                                                        let parent_disp = p
                                                            .parent()
                                                            .map(Path::to_string_lossy)
                                                            .unwrap_or_default();
                                                        ui.horizontal(|ui| {
                                                            let resp = ui
                                                                .add_enabled(
                                                                    exists,
                                                                    egui::Button::selectable(
                                                                        false, fname,
                                                                    )
                                                                    .truncate(),
                                                                )
                                                                .on_hover_text(format!(
                                                                    "{}{}",
                                                                    p.display(),
                                                                    if exists {
                                                                        ""
                                                                    } else {
                                                                        " (missing on disk)"
                                                                    }
                                                                ));
                                                            if resp.clicked() {
                                                                clicked_recent = Some(p.clone());
                                                            }
                                                            if !exists {
                                                                ui.colored_label(
                                                                    tok.warn_fg,
                                                                    "(missing)",
                                                                );
                                                            } else {
                                                                ui.weak(truncate_left(
                                                                    &parent_disp,
                                                                    26,
                                                                ));
                                                            }
                                                        });
                                                    }
                                                });
                                            if let Some(p) = clicked_recent {
                                                action = Some(
                                                    WelcomeGalleryAction::OpenRecentPath(p),
                                                );
                                            }
                                            if ui
                                                .small_button("Clear Recent List")
                                                .on_hover_text(
                                                    "Clear all entries from the recent projects list",
                                                )
                                                .clicked()
                                            {
                                                action =
                                                    Some(WelcomeGalleryAction::ClearRecentFiles);
                                            }
                                        }
                                    });

                                    static_card(ui, Some("Quick-Launch Featured Demos"), |ui| {
                                        ui.spacing_mut().item_spacing.y = 5.0;
                                        for (id, icon, lbl) in [
                                            (
                                                SampleProjectId::CamTortureBlock,
                                                IconKind::StepModel,
                                                "CAM Torture Block (3D STEP - 8 Ops)",
                                            ),
                                            (
                                                SampleProjectId::AdaptiveRest,
                                                IconKind::Adaptive2D,
                                                "2D Adaptive Roughing + Rest Machining",
                                            ),
                                            (
                                                SampleProjectId::VCarveSignInlay,
                                                IconKind::VCarve,
                                                "V-Carve Sign & Mated Male V-Inlay",
                                            ),
                                        ] {
                                            if icon_button(
                                                ui,
                                                icon,
                                                Some(lbl),
                                                "Load ready-to-simulate sample job in a new tab",
                                            )
                                            .clicked()
                                            {
                                                action = Some(WelcomeGalleryAction::LoadSample(id));
                                            }
                                        }
                                    });
                                },
                            );
                        });

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.weak(
                            "Tip: Ctrl+T New Tab | Ctrl+O Open Project | Ctrl+K Command Palette | F1 Shortcuts",
                        );
                        ui.add_space(16.0);
                    });
                });
        });

    action
}

/// Renders the filterable **Sample Projects Gallery** modal.
pub fn show_sample_gallery_modal(
    ctx: &egui::Context,
    state: &mut SampleGalleryModalState,
) -> Option<SampleProjectId> {
    if !state.open {
        return None;
    }

    let mut picked: Option<SampleProjectId> = None;
    let mut keep_open = state.open;
    let mut close_clicked = false;
    let match_count = std::cell::Cell::new(0usize);

    let mut decode_budget = MAX_THUMBS_DECODED_PER_FRAME;

    let _ = ModalShell::new(SAMPLE_GALLERY_WINDOW_ID, "Sample Projects Gallery")
        .default_size([880.0, 620.0])
        .min_size([680.0, 480.0])
        .resizable(true)
        .show(
            ctx,
            &mut keep_open,
            |ui| {
                let tok = ThemeTokens::from_ui(ui);
                let body_w = ui.available_width().max(640.0);
                ui.set_min_width(body_w);

                ui.horizontal_wrapped(|ui| {
                    for cat in SampleCategory::ALL {
                        ui.selectable_value(&mut state.category, cat, cat.label())
                            .on_hover_text(format!(
                                "Filter sample projects by category: {}",
                                cat.label()
                            ));
                    }
                    ui.separator();
                    search_input(ui, &mut state.search_query, "Filter samples...", 180.0);
                });
                ui.separator();

                let q = state.search_query.trim().to_ascii_lowercase();
                let filtered: Vec<&SampleCardSpec> = SAMPLE_CATALOG
                    .iter()
                    .filter(|s| {
                        (state.category == SampleCategory::All || s.category == state.category)
                            && (q.is_empty()
                                || s.title.to_ascii_lowercase().contains(&q)
                                || s.summary.to_ascii_lowercase().contains(&q)
                                || s.badge.to_ascii_lowercase().contains(&q)
                                || s.id.cli_slug().contains(&q))
                    })
                    .collect();
                match_count.set(filtered.len());

                let scroll_h = modal_body_height(ui, 300.0);
                egui::ScrollArea::vertical()
                    .id_salt("sample_gallery_scroll")
                    .auto_shrink([false, false])
                    .min_scrolled_height(scroll_h)
                    .max_height(scroll_h)
                    .show(ui, |ui| {
                        let inner_w = ui.available_width().max(600.0);
                        ui.set_min_width(inner_w);
                        if filtered.is_empty() {
                            ui.add_space(48.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "No sample projects match the current filter.",
                                    )
                                    .color(tok.text_muted),
                                );
                                ui.add_space(8.0);
                                if ui
                                    .button("Clear Filter")
                                    .on_hover_text(
                                        "Reset category selection and search query to show all samples",
                                    )
                                    .clicked()
                                {
                                    state.category = SampleCategory::All;
                                    state.search_query.clear();
                                }
                            });
                            return;
                        }
                        let col_count = if inner_w >= 860.0 { 3 } else { 2 };
                        let col_gap = ui.spacing().item_spacing.x;
                        let col_w = ((inner_w - col_gap * (col_count as f32 - 1.0))
                            / col_count as f32)
                            .floor()
                            .max(240.0);
                        let thumb_w = (col_w - 20.0).max(160.0);
                        let thumb_h = (thumb_w * SAMPLE_THUMB_ASPECT_H_OVER_W).round().max(98.0);

                        let thumb_size = egui::vec2(thumb_w, thumb_h);

                        for row in filtered.chunks(col_count) {
                            ui.columns(col_count, |cols| {
                                for (col_idx, spec) in row.iter().enumerate() {
                                    let card_clicked = render_sample_gallery_card(
                                        &mut cols[col_idx],
                                        ctx,
                                        &tok,
                                        spec,
                                        thumb_size,
                                        &mut state.thumbs,
                                        &mut decode_budget,
                                    );
                                    if let Some(id) = card_clicked {
                                        picked = Some(id);
                                    }
                                }
                            });
                            ui.add_space(8.0);
                        }
                    });
            },
            |ui| {
                modal_footer(
                    ui,
                    |ui| {
                        ui.weak(format!(
                            "Showing {} of {} sample projects",
                            match_count.get(),
                            SAMPLE_CATALOG.len()
                        ));
                    },
                    |ui| {
                        if ui
                            .button("Close")
                            .on_hover_text("Close Sample Projects Gallery")
                            .clicked()
                        {
                            close_clicked = true;
                        }
                    },
                );
            },
        );

    if picked.is_some() || close_clicked {
        keep_open = false;
    }
    state.open = keep_open;
    picked
}

fn render_sample_gallery_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    tok: &ThemeTokens,
    spec: &SampleCardSpec,
    thumb_size: egui::Vec2,
    thumbs: &mut SampleThumbCache,
    decode_budget: &mut usize,
) -> Option<SampleProjectId> {
    let mut picked = None;
    let thumb_w = thumb_size.x;
    let card_hover_id = ui.scope_id().with(("sample_card_hover", spec.id));
    let was_hovered = ui.data(|d| d.get_temp::<bool>(card_hover_id).unwrap_or(false));
    let card_stroke = if was_hovered {
        Stroke::new(1.25, tok.accent)
    } else {
        Stroke::new(1.0, tok.border)
    };

    let frame_resp = egui::Frame::NONE
        .fill(tok.card_bg)
        .stroke(card_stroke)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(9, 8))
        .show(ui, |ui| {
            ui.set_min_width(thumb_w);
            ui.set_max_width(thumb_w);

            // 1. Fixed-aspect (320:198) thumbnail slot with lazy per-card texture decode
            let (thumb_rect, thumb_resp) = ui.allocate_exact_size(thumb_size, Sense::click());
            let thumb_visible = ui.is_rect_visible(thumb_rect);
            if thumb_visible {
                let thumb_radius = CornerRadius::same(4);
                let painter = ui.painter();
                painter.rect_filled(thumb_rect, thumb_radius, tok.panel_bg);

                if let Some(tex) = thumbs.texture_for(ctx, spec.id, decode_budget) {
                    egui::Image::from_texture((tex.id(), thumb_rect.size()))
                        .corner_radius(thumb_radius)
                        .paint_at(ui, thumb_rect);
                } else {
                    let icon_rect =
                        egui::Rect::from_center_size(thumb_rect.center(), egui::vec2(28.0, 28.0));
                    paint_icon(painter, icon_rect, spec.icon, tok.text_muted);
                }

                let thumb_border = if thumb_resp.hovered() {
                    Stroke::new(1.5, tok.accent)
                } else {
                    Stroke::new(1.0, tok.border)
                };
                painter.rect_stroke(thumb_rect, thumb_radius, thumb_border, StrokeKind::Inside);

                // Subtle top-right category pill over thumbnail corner
                let tag_text = spec.category.short_tag();
                let galley = painter.layout_no_wrap(
                    tag_text.to_owned(),
                    egui::FontId::proportional(10.0),
                    tok.text_primary,
                );
                let pill_size = egui::vec2(galley.size().x + 10.0, 16.0);
                let pill_rect = egui::Rect::from_min_size(
                    egui::pos2(
                        thumb_rect.right() - pill_size.x - 5.0,
                        thumb_rect.top() + 5.0,
                    ),
                    pill_size,
                );
                painter.rect(
                    pill_rect,
                    CornerRadius::same(4),
                    tok.hud_bg,
                    Stroke::new(1.0, tok.hud_border),
                    StrokeKind::Inside,
                );
                painter.galley(
                    egui::pos2(
                        pill_rect.center().x - galley.size().x * 0.5,
                        pill_rect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    tok.text_primary,
                );
            }

            let thumb_resp = thumb_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("Click to open '{}'", spec.title));
            if thumb_resp.clicked() {
                picked = Some(spec.id);
            }

            ui.add_space(6.0);

            // 2. Single-line truncated title with icon
            ui.horizontal(|ui| {
                inline_icon(ui, spec.icon, tok.accent, 14.0);
                ui.add(egui::Label::new(egui::RichText::new(spec.title).strong()).truncate())
                    .on_hover_text(spec.title);
            });

            ui.add_space(3.0);

            // 3. Technical metadata badge
            badge_pill(ui, spec.badge, BadgeTone::Info);

            ui.add_space(4.0);

            // 4. Bounded uniform-height summary box (clipped so all row cards align evenly)
            let summary_h = 44.0_f32;
            let (summary_rect, summary_resp) =
                ui.allocate_exact_size(egui::vec2(thumb_w, summary_h), Sense::hover());
            if ui.is_rect_visible(summary_rect) {
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(summary_rect)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                child.set_clip_rect(summary_rect.intersect(ui.clip_rect()));
                child.add(
                    egui::Label::new(
                        egui::RichText::new(spec.summary)
                            .small()
                            .color(tok.text_secondary),
                    )
                    .wrap(),
                );
            }
            summary_resp.on_hover_text(spec.summary);

            ui.add_space(6.0);

            // 5. Action footer row
            ui.horizontal(|ui| {
                if primary_icon_button(
                    ui,
                    IconKind::FolderOpen,
                    "Open Sample",
                    "Load this sample job into the workspace",
                )
                .clicked()
                {
                    picked = Some(spec.id);
                }
                if spec.id == SampleProjectId::CadRevisionV1
                    && ui
                        .button("Reload Rev v2")
                        .on_hover_text(
                            "Associatively reload CAD Revision v2 onto the active v1 project",
                        )
                        .clicked()
                {
                    picked = Some(SampleProjectId::CadRevisionV2Reload);
                }
            });
        });

    let hovered_now =
        frame_resp.response.hovered() || ui.rect_contains_pointer(frame_resp.response.rect);
    ui.data_mut(|d| d.insert_temp(card_hover_id, hovered_now));

    picked
}

fn welcome_action_row(ui: &mut egui::Ui, icon: IconKind, title: &str, subtitle: &str) -> bool {
    let tok = ThemeTokens::from_ui(ui);
    let mut clicked = false;
    egui::Frame::NONE
        .fill(tok.elevated_bg)
        .stroke(Stroke::new(1.0, tok.border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                inline_icon(ui, icon, tok.accent, 15.0);
                if ui.link(egui::RichText::new(title).strong()).clicked() {
                    clicked = true;
                }
            });
            ui.small(subtitle);
        });
    clicked
}

fn truncate_left(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let tail: String = s.chars().skip(count - max_chars).collect();
        format!("...{tail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_sample_cli_slugs() {
        assert_eq!(
            SampleProjectId::from_cli_slug("cam-torture"),
            Ok(SampleProjectId::CamTortureBlock)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("adaptive-rest"),
            Ok(SampleProjectId::AdaptiveRest)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("pure-2d"),
            Ok(SampleProjectId::Pure2dPanel)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("nameplate"),
            Ok(SampleProjectId::EngravedNameplate)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("vcarve"),
            Ok(SampleProjectId::VCarveSignInlay)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("multi-feature"),
            Ok(SampleProjectId::MultiFeatureBracket)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("tilted-bracket"),
            Ok(SampleProjectId::Tilted30Bracket)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("revision-v1"),
            Ok(SampleProjectId::CadRevisionV1)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("revision-v2"),
            Ok(SampleProjectId::CadRevisionV2Reload)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("sample-plate"),
            Ok(SampleProjectId::SamplePlate)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("mesh-dome"),
            Ok(SampleProjectId::SculptedMeshDome)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("mesh-wave"),
            Ok(SampleProjectId::ReliefWaveMesh)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("rotary-shaft"),
            Ok(SampleProjectId::RotaryIndexedShaft)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("rotary-wrap"),
            Ok(SampleProjectId::RotaryWrappedEngraving)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("rotary-4axis"),
            Ok(SampleProjectId::RotaryHelicalFlute)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("thread-mill"),
            Ok(SampleProjectId::ThreadMillManifold)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("two-sided-vise"),
            Ok(SampleProjectId::TwoSidedViseWorkholding)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("undercut-deburr"),
            Ok(SampleProjectId::UndercutAndDeburrBlock)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("feed-opt-pocket"),
            Ok(SampleProjectId::FeedOptPocket)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("flip-jig-softjaws"),
            Ok(SampleProjectId::FlipJigSoftJaws)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("curved-deburr-3d"),
            Ok(SampleProjectId::CurvedDeburr3D)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("dovetail-rail-keyway"),
            Ok(SampleProjectId::DovetailRailKeyway)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("svg-badge"),
            Ok(SampleProjectId::SvgBadgeSign)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("mesh-3mf-bracket"),
            Ok(SampleProjectId::Mesh3mfBracket)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("keepout-clamps"),
            Ok(SampleProjectId::KeepOutClamps)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("indexed-model-bounds"),
            Ok(SampleProjectId::IndexedModelBounds)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("fixture-plate-dowel-flip"),
            Ok(SampleProjectId::FixturePlateDowelFlip)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("rotary-crankshaft-fixture"),
            Ok(SampleProjectId::RotaryCrankshaftFixture)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("rotary-b-axis-fixture"),
            Ok(SampleProjectId::RotaryBAxisFixture)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("multi-setup-oriented-stock"),
            Ok(SampleProjectId::MultiSetupOrientedStock)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("aluminum-6063-deep-bore"),
            Ok(SampleProjectId::Aluminum6063DeepBore)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("triple-helix-overhang"),
            Ok(SampleProjectId::TripleHelixOverhang)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("reach-measure-bosses"),
            Ok(SampleProjectId::ReachMeasureBosses)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("yup-stl-rescue"),
            Ok(SampleProjectId::YupStlRescue)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("sheet-nesting-shared-tabs"),
            Ok(SampleProjectId::SheetNestingSharedTabs)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("mirrored-pair-brackets"),
            Ok(SampleProjectId::MirroredPairBrackets)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("batch-rectangular-array"),
            Ok(SampleProjectId::BatchRectangularArray)
        );
        assert_eq!(
            SampleProjectId::from_cli_slug("polar-radial-array"),
            Ok(SampleProjectId::PolarRadialArray)
        );
        assert_eq!(SAMPLE_CATALOG.len(), 37);
        assert!(SampleProjectId::from_cli_slug("nonexistent").is_err());
    }

    #[test]
    fn sample_gallery_modal_size_is_stable_across_category_and_search_filters() {
        use crate::theme::{AppTheme, apply_theme};

        let steps: &[(SampleCategory, &str)] = &[
            (SampleCategory::All, ""),
            (SampleCategory::All, ""),
            (SampleCategory::All, ""),
            (SampleCategory::Step3D, ""),
            (SampleCategory::Mesh3D, ""),
            (SampleCategory::Pure2dSketch, ""),
            (SampleCategory::VCarveTypography, ""),
            (SampleCategory::All, "rotary"),
            (SampleCategory::All, "crankshaft"),
            (SampleCategory::All, "zzzz_no_match"),
            (SampleCategory::All, "zzzz_no_match"),
            (SampleCategory::All, ""),
            (SampleCategory::All, ""),
        ];

        for theme in [AppTheme::Dark, AppTheme::Light] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut state = SampleGalleryModalState {
                open: true,
                category: SampleCategory::All,
                search_query: String::new(),
                thumbs: SampleThumbCache::default(),
            };
            let win_id = egui::Id::unique(SAMPLE_GALLERY_WINDOW_ID);
            let mut rects = Vec::with_capacity(steps.len());

            for (frame, &(cat, query)) in steps.iter().enumerate() {
                state.category = cat;
                state.search_query = query.to_string();
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::Vec2::new(1280.0, 900.0),
                        )),
                        time: Some(frame as f64 * 0.016),
                        ..Default::default()
                    },
                    |ui| {
                        let _ = show_sample_gallery_modal(ui.ctx(), &mut state);
                    },
                );
                out.textures_delta.clear();
                let rect = ctx
                    .memory(|m| m.area_rect(win_id))
                    .unwrap_or_else(|| panic!("gallery modal rect missing on frame {}", frame + 1));
                rects.push(rect);
            }

            // After initial 2-frame settlement, outer modal width & height must vary by <= 1.0 px
            // across all category pills, partial queries, 1-match, 0-match empty state, and reset!
            let base = rects[2];
            for (idx, r) in rects.iter().enumerate().skip(3) {
                let dw = (r.width() - base.width()).abs();
                let dh = (r.height() - base.height()).abs();
                assert!(
                    dw <= 1.0 && dh <= 1.0,
                    "theme={theme:?} step={} ({:?}): modal drifted by dw={dw:.2}, dh={dh:.2} ({:.1}x{:.1} vs settled {:.1}x{:.1})",
                    idx,
                    steps[idx],
                    r.width(),
                    r.height(),
                    base.width(),
                    base.height()
                );
            }
        }
    }
}
