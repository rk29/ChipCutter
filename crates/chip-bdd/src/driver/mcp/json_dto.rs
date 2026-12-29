//! JSON DTO schemas and enum/domain converters shared across [`super::McpDriver`] submodules.

use chip_cad::MeshUnitKind;
use chip_cam::{FixturePlatePreset, PinWcsZDatum};
use chip_sketch::HersheyFontKind;

pub(super) use crate::driver::json_dto_shared::{
    PlateFlipWizardSharedJson as PlateFlipWizardMcpJson,
    ReachReportSharedJson as ReachReportMcpJson, ValidateReportSharedJson as ValidateReportMcpJson,
    sim_engine_wire_arg as sim_engine_mcp_arg, sim_resolution_wire_arg as sim_resolution_mcp_arg,
    synthetic_fusion_json_error, vector_units_wire_arg as vector_units_mcp_arg,
};

pub(super) fn hershey_mcp_name(font: HersheyFontKind) -> &'static str {
    match font {
        HersheyFontKind::SimplexSans => "hershey_simplex",
        HersheyFontKind::DuplexRoman => "hershey_duplex",
        HersheyFontKind::Mono => "hershey_mono",
        HersheyFontKind::Script => "hershey_script",
    }
}

pub(super) fn mesh_unit_mcp_arg(unit: Option<MeshUnitKind>) -> Option<&'static str> {
    match unit {
        None => None,
        Some(MeshUnitKind::Millimeter) => Some("mm"),
        Some(MeshUnitKind::Inch) => Some("in"),
        Some(MeshUnitKind::Centimeter) => Some("cm"),
        Some(MeshUnitKind::Meter) => Some("m"),
        Some(MeshUnitKind::Foot) | Some(MeshUnitKind::Micron) => Some("mm"),
    }
}

pub(super) fn plate_preset_mcp_arg(preset: FixturePlatePreset) -> &'static str {
    match preset {
        FixturePlatePreset::SmwMetric20mm => "smw_metric",
        FixturePlatePreset::SmwCarveraAir20mm => "smw_carvera_air",
        FixturePlatePreset::SmwImperialHalfInch => "smw_imperial",
        FixturePlatePreset::SmwImperialOneInch => "smw_imperial_1in",
        FixturePlatePreset::SmwMicro10mm => "smw_micro",
        FixturePlatePreset::Custom => "custom",
    }
}

pub(super) fn pin_z_datum_mcp_arg(z: PinWcsZDatum) -> &'static str {
    match z {
        PinWcsZDatum::StockTop => "stock_top",
        PinWcsZDatum::PlateTop => "plate_top",
        PinWcsZDatum::PinTop => "pin_top",
        PinWcsZDatum::StockBottom => "stock_bottom",
    }
}
