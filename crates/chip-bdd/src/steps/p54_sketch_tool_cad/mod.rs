//! Phase 54 (`p54-m8`) BDD step definitions & local `StepParam` enums for the final 3 incoming
//! measurement tool `.feature` files:
//! - `behavior/sketches/sketch_dimension_and_entity_inspector.feature` (Tool B4 — 6 scenarios)
//! - `behavior/cam/cutter_and_holder_profile_caliper.feature` (Tool B5 — 8 scenarios)
//! - `behavior/cad/extended_cad_topology_and_entity_measure.feature` (Tool B6 — 11 scenarios)
//!
//! Every `When` / `Then` step routes exclusively through `BddDriver::query_*`,
//! `BddDriver::apply_measured_operation_bottom_height`, and `BddDriver::undo_measured_operation_bottom_height`,
//! logging exact observed values into `world.value_log`.

mod cad;
mod sketch;
mod tool;

use chip_tools::CutterProfileZone;

use crate::{registry::StepRegistry, template::StepParam};

// ── Local Phase 54 m8 Closed-Set `StepParam` Enums (Strictly `kebab-case`) ───────────────────────

/// Axial profile zone tokens exercised in `cutter_and_holder_profile_caliper.feature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P54CutterProfileZone {
    Flute,
    Neck,
    Shank,
    Holder,
    Taper,
}

impl P54CutterProfileZone {
    #[must_use]
    pub const fn to_zone(self) -> CutterProfileZone {
        match self {
            Self::Flute => CutterProfileZone::Flute,
            Self::Neck => CutterProfileZone::Neck,
            Self::Shank => CutterProfileZone::Shank,
            Self::Holder => CutterProfileZone::Holder,
            Self::Taper => CutterProfileZone::Taper,
        }
    }
}

impl StepParam for P54CutterProfileZone {
    const TYPE_NAME: &'static str = "P54CutterProfileZone";
    const VARIANTS: &'static [&'static str] = &["flute", "neck", "shank", "holder", "taper"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "flute" => Some(Self::Flute),
            "neck" => Some(Self::Neck),
            "shank" => Some(Self::Shank),
            "holder" => Some(Self::Holder),
            "taper" => Some(Self::Taper),
            _ => None,
        }
    }
}

/// Single-fault negative query tokens for `cutter_and_holder_profile_caliper.feature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P54CutterProfileFault {
    UnknownToolId,
    NegativeAxialHeight,
}

impl P54CutterProfileFault {
    #[must_use]
    pub const fn expected_error_code(self) -> &'static str {
        match self {
            Self::UnknownToolId => "unknown-tool-id",
            Self::NegativeAxialHeight => "negative-axial-height",
        }
    }
}

impl StepParam for P54CutterProfileFault {
    const TYPE_NAME: &'static str = "P54CutterProfileFault";
    const VARIANTS: &'static [&'static str] = &["unknown-tool-id", "negative-axial-height"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "unknown-tool-id" => Some(Self::UnknownToolId),
            "negative-axial-height" => Some(Self::NegativeAxialHeight),
            _ => None,
        }
    }
}

/// Single-entity CAD measurement target tokens for `extended_cad_topology_and_entity_measure.feature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P54CadMeasureEntityKind {
    PlanarFace,
    LinearEdge,
    CircularEdge,
    ModelVertex,
}

impl StepParam for P54CadMeasureEntityKind {
    const TYPE_NAME: &'static str = "P54CadMeasureEntityKind";
    const VARIANTS: &'static [&'static str] = &[
        "planar-face",
        "linear-edge",
        "circular-edge",
        "model-vertex",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "planar-face" => Some(Self::PlanarFace),
            "linear-edge" => Some(Self::LinearEdge),
            "circular-edge" => Some(Self::CircularEdge),
            "model-vertex" => Some(Self::ModelVertex),
            _ => None,
        }
    }
}

/// Single-fault negative query tokens for `extended_cad_topology_and_entity_measure.feature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P54CadMeasureFault {
    UnknownFaceId,
    UnknownEdgeId,
}

impl P54CadMeasureFault {
    #[must_use]
    pub const fn expected_error_code(self) -> &'static str {
        match self {
            Self::UnknownFaceId => "unknown-face-id",
            Self::UnknownEdgeId => "unknown-edge-id",
        }
    }
}

impl StepParam for P54CadMeasureFault {
    const TYPE_NAME: &'static str = "P54CadMeasureFault";
    const VARIANTS: &'static [&'static str] = &["unknown-face-id", "unknown-edge-id"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "unknown-face-id" => Some(Self::UnknownFaceId),
            "unknown-edge-id" => Some(Self::UnknownEdgeId),
            _ => None,
        }
    }
}

/// Registers all Tool-B4, Tool-B5, and Tool-B6 incoming BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    reg.register_param::<P54CutterProfileZone>();
    reg.register_param::<P54CutterProfileFault>();
    reg.register_param::<P54CadMeasureEntityKind>();
    reg.register_param::<P54CadMeasureFault>();

    sketch::register(reg);
    tool::register(reg);
    cad::register(reg);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gen_ctx::GenCtx, world::BddWorld};

    #[test]
    fn p54_m8_param_enums_parse_all_variants_and_reject_unknown() {
        for &tok in P54CutterProfileZone::VARIANTS {
            assert!(P54CutterProfileZone::parse(tok).is_some());
        }
        assert!(P54CutterProfileZone::parse("invalid").is_none());

        for &tok in P54CutterProfileFault::VARIANTS {
            assert!(P54CutterProfileFault::parse(tok).is_some());
        }
        assert!(P54CutterProfileFault::parse("invalid").is_none());

        for &tok in P54CadMeasureEntityKind::VARIANTS {
            assert!(P54CadMeasureEntityKind::parse(tok).is_some());
        }
        assert!(P54CadMeasureEntityKind::parse("invalid").is_none());

        for &tok in P54CadMeasureFault::VARIANTS {
            assert!(P54CadMeasureFault::parse(tok).is_some());
        }
        assert!(P54CadMeasureFault::parse("invalid").is_none());
    }

    #[test]
    fn negative_verifiers_reject_missing_state() {
        let mut world = BddWorld::new(GenCtx::new(7));
        assert!(sketch::then_sketch_inspection_rejected_not_found(&mut world).is_err());
        assert!(
            tool::then_cutter_profile_query_rejected(
                &mut world,
                P54CutterProfileFault::UnknownToolId
            )
            .is_err()
        );
        assert!(
            cad::then_cad_measure_query_rejected(&mut world, P54CadMeasureFault::UnknownFaceId)
                .is_err()
        );
        assert!(
            sketch::then_inspected_sketch_reports_mirrored_text_orientation(&mut world).is_err()
        );
        assert!(cad::then_every_surface_face_outward_normal(&mut world).is_err());
        assert!(cad::then_curved_periodic_sleeve_closed_boundary(&mut world).is_err());
    }
}
