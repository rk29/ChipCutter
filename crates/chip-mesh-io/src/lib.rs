//! UI-agnostic triangle mesh file codecs (`STL` binary & ASCII, Wavefront `OBJ`, and `3MF` OPC
//! archives) plus binary STL encoding (`chip-mesh-io`).
//!
//! Operates purely on `chip-math` coordinates and standard I/O/ZIP primitives with zero B-Rep or
//! CAD kernel dependencies, so both `chip-cad` and `chip-fixtures` share one canonical mesh codec
//! layer without circular dependencies.

#![deny(unsafe_code)]

pub mod obj;
pub mod stl;
pub mod threemf;

use chip_math::DVec3;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use obj::parse_obj;
pub use stl::{encode_binary_stl, parse_stl};
pub use threemf::{MAX_3MF_ARCHIVE_ENTRIES, MAX_3MF_TRIANGLES, MAX_MESH_UNPACK_BYTES, parse_3mf};

/// Errors returned while parsing a triangle mesh file (`STL`, `OBJ`, or `3MF`).
#[derive(Debug, Error)]
pub enum MeshIoError {
    #[error("mesh file is empty")]
    EmptyInput,
    #[error("failed to parse triangle mesh ({format}): {detail}")]
    Parse {
        format: &'static str,
        detail: String,
    },
    #[error("unsupported mesh file format '{extension}' (expected .stl, .obj, or .3mf)")]
    UnsupportedFormat { extension: String },
    #[error("unsafe archive entry path '{entry_path}' rejected in 3MF container")]
    UnsafeArchivePath { entry_path: String },
    #[error("3MF archive exceeds maximum allowed uncompressed size ({limit_bytes} bytes)")]
    ArchiveTooLarge { limit_bytes: u64 },
    #[error("I/O error reading mesh file: {0}")]
    Io(#[from] std::io::Error),
}

/// Source file format of an imported triangle mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshFormat {
    StlBinary,
    StlAscii,
    Obj,
    ThreeMf,
}

impl MeshFormat {
    pub const fn label(self) -> &'static str {
        match self {
            Self::StlBinary => "Binary STL",
            Self::StlAscii => "ASCII STL",
            Self::Obj => "Wavefront OBJ",
            Self::ThreeMf => "3MF (OPC Archive)",
        }
    }

    pub const fn is_unitless_by_spec(self) -> bool {
        matches!(self, Self::StlBinary | Self::StlAscii | Self::Obj)
    }
}

/// Length unit of coordinates inside an imported triangle mesh prior to `f64` mm normalization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MeshUnitKind {
    #[default]
    Millimeter,
    Centimeter,
    Meter,
    Inch,
    Foot,
    Micron,
}

impl MeshUnitKind {
    pub const ALL: [Self; 6] = [
        Self::Millimeter,
        Self::Inch,
        Self::Centimeter,
        Self::Meter,
        Self::Foot,
        Self::Micron,
    ];

    pub const fn scale_to_mm(self) -> f64 {
        match self {
            Self::Millimeter => 1.0,
            Self::Centimeter => 10.0,
            Self::Meter => 1000.0,
            Self::Inch => 25.4,
            Self::Foot => 304.8,
            Self::Micron => 0.001,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Millimeter => "Millimeters (mm)",
            Self::Centimeter => "Centimeters (cm)",
            Self::Meter => "Meters (m)",
            Self::Inch => "Inches (in)",
            Self::Foot => "Feet (ft)",
            Self::Micron => "Microns (µm)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Millimeter => "mm",
            Self::Centimeter => "cm",
            Self::Meter => "m",
            Self::Inch => "in",
            Self::Foot => "ft",
            Self::Micron => "um",
        }
    }

    /// Returns the canonical 3MF `<model unit="...">` attribute value.
    pub const fn threemf_attr_name(self) -> &'static str {
        match self {
            Self::Millimeter => "millimeter",
            Self::Centimeter => "centimeter",
            Self::Meter => "meter",
            Self::Inch => "inch",
            Self::Foot => "foot",
            Self::Micron => "micron",
        }
    }

    pub fn from_str_loose(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => {
                Some(Self::Millimeter)
            }
            "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => {
                Some(Self::Centimeter)
            }
            "m" | "meter" | "meters" | "metre" | "metres" => Some(Self::Meter),
            "in" | "inch" | "inches" => Some(Self::Inch),
            "ft" | "foot" | "feet" => Some(Self::Foot),
            "um" | "µm" | "micron" | "microns" => Some(Self::Micron),
            _ => None,
        }
    }
}

/// Raw parsed triangle list in source file units prior to scaling and vertex welding.
#[derive(Debug, Clone, PartialEq)]
pub struct RawMeshData {
    pub name: String,
    pub format: MeshFormat,
    pub detected_unit: Option<MeshUnitKind>,
    pub raw_triangles: Vec<[DVec3; 3]>,
}

/// Returns `true` if `ext` (without leading dot, case-insensitive) is a supported mesh format.
pub fn is_mesh_extension(ext: &str) -> bool {
    ext.eq_ignore_ascii_case("stl")
        || ext.eq_ignore_ascii_case("obj")
        || ext.eq_ignore_ascii_case("3mf")
}

/// Inspects `source_name` extension and parses `bytes` into raw triangles in source file units.
pub fn parse_mesh_bytes(source_name: &str, bytes: &[u8]) -> Result<RawMeshData, MeshIoError> {
    if bytes.is_empty() {
        return Err(MeshIoError::EmptyInput);
    }

    let ext = std::path::Path::new(source_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    match ext.as_str() {
        "stl" => parse_stl(source_name, bytes),
        "obj" => parse_obj(source_name, bytes),
        "3mf" => parse_3mf(source_name, bytes),
        other => Err(MeshIoError::UnsupportedFormat {
            extension: other.to_string(),
        }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn encodes_and_roundtrips_binary_stl_including_solid_header_trap() {
        let tris = vec![
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(10.0, 0.0, 0.0),
                DVec3::new(0.0, 5.0, 0.0),
            ],
            [
                DVec3::new(10.0, 0.0, 0.0),
                DVec3::new(10.0, 5.0, 0.0),
                DVec3::new(0.0, 5.0, 0.0),
            ],
        ];
        let bytes = encode_binary_stl("solid looks_like_ascii_but_is_binary", &tris);
        let parsed = parse_stl("trap.stl", &bytes).unwrap();
        assert_eq!(parsed.format, MeshFormat::StlBinary);
        assert_eq!(parsed.raw_triangles.len(), 2);
        assert_eq!(parsed.raw_triangles[0][1], DVec3::new(10.0, 0.0, 0.0));
    }

    #[test]
    fn rejects_3mf_zip_slip_and_exponential_component_dag() {
        let mut bad_zip = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut bad_zip);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("../escape.model", opts).unwrap();
            zw.write_all(b"<model/>").unwrap();
            zw.finish().unwrap();
        }
        let err = parse_3mf("evil.3mf", &bad_zip.into_inner()).unwrap_err();
        assert!(matches!(err, MeshIoError::UnsafeArchivePath { .. }));

        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8"?><model unit="millimeter"><resources>"#,
        );
        xml.push_str(r#"<object id="1" type="model"><mesh><vertices>"#);
        xml.push_str(
            r#"<vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/>"#,
        );
        xml.push_str("</vertices><triangles>");
        for _ in 0..200 {
            xml.push_str(r#"<triangle v1="0" v2="1" v3="2"/>"#);
        }
        xml.push_str("</triangles></mesh></object>");
        for lvl in 2..=17 {
            let prev = lvl - 1;
            xml.push_str(&format!(
                r#"<object id="{lvl}" type="model"><components><component objectid="{prev}"/><component objectid="{prev}"/></components></object>"#
            ));
        }
        xml.push_str(r#"</resources><build><item objectid="17"/></build></model>"#);

        let mut dag_zip = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut dag_zip);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("3D/3dmodel.model", opts).unwrap();
            zw.write_all(xml.as_bytes()).unwrap();
            zw.finish().unwrap();
        }
        let dag_err = parse_3mf("dag.3mf", &dag_zip.into_inner()).unwrap_err();
        assert!(
            matches!(dag_err, MeshIoError::Parse { .. }),
            "expected Parse triangle-cap error, got {dag_err:?}"
        );
    }
}
