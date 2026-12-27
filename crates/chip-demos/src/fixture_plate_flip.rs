//! Built-in **Modular Fixture Plate & Dowel-Pin Flip** sample project
//! (`--sample fixture-plate-dowel-flip`, Milestone 110).
//!
//! Showcases the complete Phase 29 three-setup modular fixture-plate workflow on a prismatic
//! `100 × 70 × 12 mm` aluminum mounting plate starting from rough stock:
//! - **Setup 0 — Vise Dowel-Prep (`G54`):** Holds rough stock in a machinist vise and pre-bores
//!   two `Ø6.02 mm` registration dowel holes spaced at an exact integer multiple of the SMW
//!   `20 mm` fixture plate grid pitch.
//! - **Setup 1 — Fixture Plate Op 1 (`G54`):** Transfers onto an SMW `20 mm` modular fixture plate
//!   with grid-snapped dowel pins, low-profile bolt-down clamps on threaded holes, probed-pin WCS
//!   anchored to `Pin 1 @ Plate Top` (with opt-in probe macro header), localized facing window
//!   clear of pins & clamps, and perimeter 2D Contour with holding tabs.
//! - **Setup 2 — 180° Flipped Plate Op 2 (`G55`):** Flips `180°` onto the same reamed plate holes
//!   with `FromPrecedingSetup` Tri-Dexel stock carryover, probed `Pin 1 @ Plate Top` WCS, and
//!   bottom hat-stock facing.

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, FixturePlatePreset, PinWcsZDatum, Setup, StockConfig, WcsOriginMode,
    WorkOffsetSlot,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{
    FixturePlateWorkflowConfig, FlipAxis, FlipJigPinCount, ModelEntry, ProjectCommand,
    ProjectDocument, ProjectSession, QueryContext,
};
use chip_tools::{CutterGeometry, Tool};

/// Builds the built-in **Modular Fixture Plate & Dowel-Pin Flip** [`ProjectDocument`]
/// (`--sample fixture-plate-dowel-flip`).
pub fn build_fixture_plate_dowel_flip_project(
    doc: &CadDocument,
    model_path: String,
    sha256_hex: &str,
    available_tools: &[Tool],
) -> ProjectDocument {
    let mut proj = ProjectDocument::new("Modular Fixture Plate & Dowel-Pin Flip");
    proj.display_units = DisplayUnit::Millimeter;
    proj.models = vec![ModelEntry::new("model_1", &model_path, sha256_hex)];

    for t in available_tools {
        if matches!(
            t.geometry,
            CutterGeometry::FlatEndmill { .. } | CutterGeometry::TwistDrill { .. }
        ) {
            proj.ensure_tool_embedded(t);
        }
    }

    let mut setup_1 = Setup::new(
        "setup_1",
        "Setup 1 — Fixture Plate Op 1 (G54)",
        WorkOffsetSlot::G54,
    );
    setup_1.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup_1.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        top_offset_z: ParamLength::from_mm(1.5),
        bottom_offset_z: ParamLength::from_mm(2.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    setup_1.auto_avoid_fixtures_on_rapids = true;
    proj.setups = vec![setup_1];

    let mut cfg = FixturePlateWorkflowConfig::for_preset(FixturePlatePreset::SmwMetric20mm);
    cfg.flip_axis = FlipAxis::XAxis;
    cfg.pin_count = FlipJigPinCount::TwoOnAxis;
    cfg.pin_diameter_mm = 6.0;
    cfg.pin_protrusion_mm = 6.0;
    cfg.pin_bore_depth_mm = 8.0;
    cfg.clamp_count = 2;
    cfg.include_vise_prep_setup = true;
    cfg.anchor_wcs_to_reference_pin = true;
    cfg.z_datum = PinWcsZDatum::PlateTop;
    cfg.emit_probe_datum_macro = true;
    cfg.include_localized_facing = true;
    cfg.include_perimeter_tabs = true;
    cfg.include_setup2_hat_facing = true;

    let mut session = ProjectSession::new(proj);
    let ctx = QueryContext::empty().with_primary_cad(doc);
    let _ = session.execute_with_context(
        ProjectCommand::ApplyFixturePlateWizard {
            setup_idx: 0,
            config: Box::new(cfg),
        },
        &ctx,
    );

    session.into_document()
}
