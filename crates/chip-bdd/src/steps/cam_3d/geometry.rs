//! Domain-specific 3D mesh/STEP geometry and specialty undercut cutter builders
//! reusing [`crate::steps::common`].

use chip_math::DisplayUnit;
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};
use monstertruck_modeling::{Point3, Vector3, Wire, builder};

use crate::{
    registry::StepError,
    steps::common::{encode_binary_stl_f32, serialize_solid_step},
};

pub(super) fn make_slot_mill(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    cutting_thickness_mm: f64,
    neck_diameter_mm: f64,
    neck_length_mm: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm T-Slot Cutter"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: (neck_length_mm + cutting_thickness_mm + 6.0).max(28.0),
        geometry: CutterGeometry::SlotMill {
            diameter_mm,
            cutting_thickness_mm,
            corner_radius_mm: 0.2,
            neck_diameter_mm,
            neck_length_mm,
            shank_diameter_mm: neck_diameter_mm.max(6.0),
            overall_length_mm: 60.0,
            flutes: 4,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_slot",
            name: "Aluminum 6061 T-Slot",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 4,
            surface_speed_m_min: 150.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: cutting_thickness_mm * 0.8,
            default_stepover_mm: 1.0,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

pub(super) fn make_dovetail_cutter(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    side_angle_deg: f64,
    cutting_height_mm: f64,
    neck_diameter_mm: f64,
    neck_length_mm: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm {side_angle_deg:.0}deg Dovetail Cutter"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: (neck_length_mm + cutting_height_mm + 6.0).max(28.0),
        geometry: CutterGeometry::DovetailCutter {
            diameter_mm,
            side_angle_deg,
            cutting_height_mm,
            corner_radius_mm: 0.2,
            neck_diameter_mm,
            neck_length_mm,
            shank_diameter_mm: neck_diameter_mm.max(6.0),
            overall_length_mm: 60.0,
            flutes: 4,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_dove",
            name: "Aluminum 6061 Dovetail",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 4,
            surface_speed_m_min: 140.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: cutting_height_mm,
            default_stepover_mm: 0.8,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

/// Builds a watertight binary STL of a flat plate `[-lx/2..lx/2] x [-ly/2..ly/2]` at height `base_h`
/// topped by a centered raised cylindrical boss of radius `boss_r` and height `boss_h`, creating a
/// crisp concave corner crease around `r = boss_r` surrounded by a wide flat plateau.
pub(super) fn build_bossed_plate_stl(
    lx: f64,
    ly: f64,
    base_h: f64,
    boss_r: f64,
    boss_h: f64,
    grid_n: usize,
) -> Vec<u8> {
    let half_x = 0.5 * lx;
    let half_y = 0.5 * ly;
    let dx = lx / grid_n as f64;
    let dy = ly / grid_n as f64;
    let top_z = |x: f64, y: f64| -> f64 {
        let r = x.hypot(y);
        if r <= boss_r {
            // Smooth crown on top of a steep cylindrical shoulder so there is a sharp concave valley at r = boss_r
            let u = (r / boss_r).clamp(0.0, 1.0);
            base_h + boss_h * (0.75 + 0.25 * (1.0 - u * u))
        } else {
            base_h
        }
    };

    let mut tris: Vec<[[f32; 3]; 3]> = Vec::with_capacity(grid_n * grid_n * 2 + grid_n * 8 + 2);
    for iy in 0..grid_n {
        let y0 = -half_y + iy as f64 * dy;
        let y1 = -half_y + (iy + 1) as f64 * dy;
        for ix in 0..grid_n {
            let x0 = -half_x + ix as f64 * dx;
            let x1 = -half_x + (ix + 1) as f64 * dx;
            let p00 = [x0 as f32, y0 as f32, top_z(x0, y0) as f32];
            let p10 = [x1 as f32, y0 as f32, top_z(x1, y0) as f32];
            let p11 = [x1 as f32, y1 as f32, top_z(x1, y1) as f32];
            let p01 = [x0 as f32, y1 as f32, top_z(x0, y1) as f32];
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }

    // Bottom face (Z = 0)
    let b00 = [-half_x as f32, -half_y as f32, 0.0];
    let b10 = [half_x as f32, -half_y as f32, 0.0];
    let b11 = [half_x as f32, half_y as f32, 0.0];
    let b01 = [-half_x as f32, half_y as f32, 0.0];
    tris.push([b00, b11, b10]);
    tris.push([b00, b01, b11]);

    // Perimeter side walls
    for ix in 0..grid_n {
        let x0 = -half_x + ix as f64 * dx;
        let x1 = -half_x + (ix + 1) as f64 * dx;
        // Front wall (-Y)
        let f0 = [x0 as f32, -half_y as f32, 0.0];
        let f1 = [x1 as f32, -half_y as f32, 0.0];
        let f2 = [x1 as f32, -half_y as f32, top_z(x1, -half_y) as f32];
        let f3 = [x0 as f32, -half_y as f32, top_z(x0, -half_y) as f32];
        tris.push([f0, f2, f1]);
        tris.push([f0, f3, f2]);
        // Back wall (+Y)
        let k0 = [x0 as f32, half_y as f32, 0.0];
        let k1 = [x1 as f32, half_y as f32, 0.0];
        let k2 = [x1 as f32, half_y as f32, top_z(x1, half_y) as f32];
        let k3 = [x0 as f32, half_y as f32, top_z(x0, half_y) as f32];
        tris.push([k0, k1, k2]);
        tris.push([k0, k2, k3]);
    }
    for iy in 0..grid_n {
        let y0 = -half_y + iy as f64 * dy;
        let y1 = -half_y + (iy + 1) as f64 * dy;
        // Left wall (-X)
        let l0 = [-half_x as f32, y0 as f32, 0.0];
        let l1 = [-half_x as f32, y1 as f32, 0.0];
        let l2 = [-half_x as f32, y1 as f32, top_z(-half_x, y1) as f32];
        let l3 = [-half_x as f32, y0 as f32, top_z(-half_x, y0) as f32];
        tris.push([l0, l1, l2]);
        tris.push([l0, l2, l3]);
        // Right wall (+X)
        let r0 = [half_x as f32, y0 as f32, 0.0];
        let r1 = [half_x as f32, y1 as f32, 0.0];
        let r2 = [half_x as f32, y1 as f32, top_z(half_x, y1) as f32];
        let r3 = [half_x as f32, y0 as f32, top_z(half_x, y0) as f32];
        tris.push([r0, r2, r1]);
        tris.push([r0, r3, r2]);
    }

    encode_binary_stl_f32(&tris)
}

/// Builds a watertight binary STL of a lobed/tapered rotary shaft centered along the X axis
/// (`X in [-len/2, +len/2]`, radial envelope `<= base_r + lobe_amp`).
pub(super) fn build_rotary_shaft_stl(
    len_mm: f64,
    base_r_mm: f64,
    lobe_amp_mm: f64,
    n_u: usize,
    n_th: usize,
) -> Vec<u8> {
    let half_l = 0.5 * len_mm;
    let du = len_mm / n_u as f64;
    let dth = std::f64::consts::TAU / n_th as f64;
    let radius_at = |u: f64, th: f64| -> f64 {
        let u_norm = (u / half_l).clamp(-1.0, 1.0);
        let axial_env = 0.5 * (1.0 + (std::f64::consts::PI * u_norm).cos());
        let lobe = 0.5 * (1.0 + (2.0 * th).cos());
        base_r_mm + lobe_amp_mm * axial_env * lobe
    };
    let pt = |u: f64, th: f64| -> [f32; 3] {
        let r = radius_at(u, th);
        [u as f32, (r * th.cos()) as f32, (r * th.sin()) as f32]
    };

    let mut tris: Vec<[[f32; 3]; 3]> = Vec::with_capacity(n_u * n_th * 2 + n_th * 2);
    for iu in 0..n_u {
        let u0 = -half_l + iu as f64 * du;
        let u1 = -half_l + (iu + 1) as f64 * du;
        for ith in 0..n_th {
            let th0 = ith as f64 * dth;
            let th1 = ((ith + 1) % n_th) as f64 * dth;
            let p00 = pt(u0, th0);
            let p10 = pt(u1, th0);
            let p11 = pt(u1, th1);
            let p01 = pt(u0, th1);
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }

    // End caps at -half_l and +half_l
    let c_neg = [-half_l as f32, 0.0, 0.0];
    let c_pos = [half_l as f32, 0.0, 0.0];
    for ith in 0..n_th {
        let th0 = ith as f64 * dth;
        let th1 = ((ith + 1) % n_th) as f64 * dth;
        tris.push([c_neg, pt(-half_l, th1), pt(-half_l, th0)]);
        tris.push([c_pos, pt(half_l, th0), pt(half_l, th1)]);
    }

    encode_binary_stl_f32(&tris)
}

/// Extrudes a closed XZ polygon (ordered CCW in XZ viewed from -Y, extruded along +Y by `ly`).
pub(super) fn build_extruded_xz_profile_step(
    xz_pts: &[(f64, f64)],
    ly: f64,
    filename: &str,
) -> Result<String, StepError> {
    let verts: Vec<_> = xz_pts
        .iter()
        .map(|&(x, z)| builder::vertex(Point3::new(x, 0.0, z)))
        .collect();
    let mut edges = Vec::with_capacity(verts.len());
    for i in 0..verts.len() {
        edges.push(builder::line(&verts[i], &verts[(i + 1) % verts.len()]));
    }
    let profile_wire: Wire = edges.into();
    let front_face = builder::try_attach_plane(vec![profile_wire.inverse()])
        .map_err(|e| StepError::Execution(format!("attach extruded XZ profile plane: {e}")))?;
    let solid = builder::extrude(&front_face, Vector3::new(0.0, ly, 0.0));
    serialize_solid_step(solid, filename)
}
