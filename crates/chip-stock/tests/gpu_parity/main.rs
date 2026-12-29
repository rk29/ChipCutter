#![cfg(feature = "gpu-compute")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_math::{DVec3, DisplayUnit};
use chip_stock::{RadialCutterProfile, SweepToolSpec};
use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

mod cylindrical;
mod heightfield;
mod metrology_and_finish;
mod tridexel;
mod tridexel_undercut_and_oriented;

pub(crate) fn make_tool(id: &str, stickout_mm: f64, geometry: CutterGeometry) -> SweepToolSpec {
    let is_flat_endmill = matches!(geometry, CutterGeometry::FlatEndmill { .. });
    let tool = Tool {
        id: ToolId(id.to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: id.to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Mist,
        stickout_length_mm: stickout_mm,
        geometry,
        presets: Vec::new(),
    };
    SweepToolSpec {
        profile: RadialCutterProfile::from_tool(&tool),
        is_flat_endmill,
    }
}

pub(crate) fn all_seven_tools() -> Vec<SweepToolSpec> {
    vec![
        // 0: FlatEndmill
        make_tool(
            "flat",
            22.0,
            CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 14.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        // 1: BallEndmill
        make_tool(
            "ball",
            24.0,
            CutterGeometry::BallEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 12.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        // 2: BullNoseEndmill
        make_tool(
            "bullnose",
            24.0,
            CutterGeometry::BullNoseEndmill {
                diameter_mm: 8.0,
                corner_radius_mm: 1.5,
                flute_length_mm: 16.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 8.0,
                flutes: 4,
            },
        ),
        // 3: ChamferMill / V-Bit
        make_tool(
            "vbit",
            22.0,
            CutterGeometry::ChamferMill {
                diameter_mm: 10.0,
                tip_diameter_mm: 0.2,
                included_angle_deg: 90.0,
                flute_length_mm: 12.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 10.0,
                flutes: 2,
            },
        ),
        // 4: TwistDrill
        make_tool(
            "drill",
            32.0,
            CutterGeometry::TwistDrill {
                diameter_mm: 5.0,
                point_angle_deg: 118.0,
                flute_length_mm: 28.0,
                overall_length_mm: 65.0,
                shank_diameter_mm: 5.0,
                flutes: 2,
            },
        ),
        // 5: FaceMill
        make_tool(
            "facemill",
            30.0,
            CutterGeometry::FaceMill {
                cutting_diameter_mm: 16.0,
                outside_diameter_mm: 20.0,
                corner_radius_mm: 1.0,
                flute_length_mm: 8.0,
                overall_length_mm: 45.0,
                shank_diameter_mm: 12.0,
                flutes: 4,
            },
        ),
        // 6: ThreadMill (multi-form)
        make_tool(
            "threadmill",
            25.0,
            CutterGeometry::ThreadMill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.5,
                neck_length_mm: 18.0,
                pitch_mm: 1.25,
                teeth_count: 4,
                thread_angle_deg: 60.0,
                flute_length_mm: 6.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
    ]
}

pub(crate) fn make_box_trimesh(min: DVec3, max: DVec3) -> chip_bvh::TriMesh3D {
    let verts = vec![
        DVec3::new(min.x, min.y, min.z),
        DVec3::new(max.x, min.y, min.z),
        DVec3::new(max.x, max.y, min.z),
        DVec3::new(min.x, max.y, min.z),
        DVec3::new(min.x, min.y, max.z),
        DVec3::new(max.x, min.y, max.z),
        DVec3::new(max.x, max.y, max.z),
        DVec3::new(min.x, max.y, max.z),
    ];
    let tris: [[u32; 3]; 12] = [
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [3, 7, 6],
        [3, 6, 2],
        [0, 4, 7],
        [0, 7, 3],
        [1, 2, 6],
        [1, 6, 5],
    ];
    chip_bvh::TriMesh3D::from_indexed(verts, &tris)
}

pub(crate) fn make_cylinder_trimesh_x(
    u_min: f64,
    u_max: f64,
    radius: f64,
    segs: usize,
) -> chip_bvh::TriMesh3D {
    let mut verts = Vec::with_capacity(2 + 2 * segs);
    verts.push(DVec3::new(u_min, 0.0, 0.0)); // 0: min cap center
    verts.push(DVec3::new(u_max, 0.0, 0.0)); // 1: max cap center
    for i in 0..segs {
        let ang = (i as f64 / segs as f64) * std::f64::consts::TAU;
        let (s, c) = ang.sin_cos();
        verts.push(DVec3::new(u_min, radius * s, radius * c));
        verts.push(DVec3::new(u_max, radius * s, radius * c));
    }
    let mut tris = Vec::with_capacity(segs * 4);
    for i in 0..segs {
        let j = (i + 1) % segs;
        let a0 = (2 + 2 * i) as u32;
        let b0 = (2 + 2 * i + 1) as u32;
        let a1 = (2 + 2 * j) as u32;
        let b1 = (2 + 2 * j + 1) as u32;
        // Side quads (outward CCW)
        tris.push([a0, b0, b1]);
        tris.push([a0, b1, a1]);
        // End caps
        tris.push([0, a0, a1]);
        tris.push([1, b1, b0]);
    }
    chip_bvh::TriMesh3D::from_indexed(verts, &tris)
}
