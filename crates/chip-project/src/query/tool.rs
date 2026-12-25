//! Cutter, taper & holder profile caliper query handler (`ProjectQuery::InspectToolProfile`,
//! Tool B5).

use chip_tools::{ToolCaliperError, ToolProfileReport, inspect_tool_profile};

use crate::document::ProjectDocument;

use super::{QueryContext, QueryError};

pub(crate) fn handle_inspect_tool_profile(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    tool_id: &str,
    probe_dz_mm: &[f64],
) -> Result<ToolProfileReport, QueryError> {
    let tool = doc
        .tools
        .iter()
        .find(|t| t.id.0 == tool_id)
        .or_else(|| {
            ctx.tool_library
                .and_then(|lib| lib.tools.iter().find(|t| t.id.0 == tool_id))
        })
        .ok_or_else(|| QueryError::ToolNotFound {
            tool_id: tool_id.to_string(),
        })?;

    inspect_tool_profile(tool, probe_dz_mm).map_err(|e| match e {
        ToolCaliperError::NegativeAxialHeight { dz_mm } => {
            QueryError::NegativeAxialHeight { dz_mm }
        }
        ToolCaliperError::NonFiniteAxialHeight => QueryError::InvalidProbeGeometry {
            reason: "axial height dZ must be finite".to_string(),
        },
    })
}
