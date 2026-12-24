#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Headless GUI Entity Inspector integration test for segmented STL/mesh 2.5D features:
//! - Verifies imported prismatic STL models surface extracted planar faces, internal cylindrical
//!   holes (with diameters), external cylindrical bosses (with diameters), and selectable edges
//!   alongside mesh triangle/watertight statistics in the Entity Inspector.
//! - Verifies selecting a segmented STL face (`PickTarget::Face`) renders full B-Rep face
//!   details (rather than short-circuiting out of the inspector).
//! - Verifies 10-frame layout stability (`<= 1.0 px`) and zero forbidden exotic Unicode glyphs.

use std::f64::consts::TAU;

use chip_cad::{MeshUnitKind, PickTarget, SurfaceKind, encode_binary_stl};
use chip_gui::{WorkspacePane, app::ChipCutterApp, panels::InspectorFocus};
use chip_math::DVec3;

const BANNED_GLYPHS: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];

fn push_quad(tris: &mut Vec<[DVec3; 3]>, a: DVec3, b: DVec3, c: DVec3, d: DVec3) {
    tris.push([a, b, c]);
    tris.push([a, c, d]);
}

#[allow(clippy::too_many_arguments)]
fn push_rect_with_circle_ring(
    tris: &mut Vec<[DVec3; 3]>,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    z: f64,
    cx: f64,
    cy: f64,
    r: f64,
    n_seg: usize,
    up: bool,
) {
    let q = n_seg / 4;
    let ring: Vec<DVec3> = (0..n_seg)
        .map(|i| {
            let theta = (i as f64) * TAU / (n_seg as f64);
            DVec3::new(cx + r * theta.cos(), cy + r * theta.sin(), z)
        })
        .collect();
    let corners = [
        DVec3::new(x1, y1, z),
        DVec3::new(x0, y1, z),
        DVec3::new(x0, y0, z),
        DVec3::new(x1, y0, z),
    ];
    let mut emit = |a: DVec3, b: DVec3, c: DVec3| {
        if up {
            tris.push([a, b, c]);
        } else {
            tris.push([a, c, b]);
        }
    };
    for qi in 0..4 {
        let corner = corners[qi];
        let next_corner = corners[(qi + 1) % 4];
        let start_i = qi * q;
        for step in 0..q {
            emit(
                corner,
                ring[(start_i + step + 1) % n_seg],
                ring[start_i + step],
            );
        }
        emit(corner, next_corner, ring[(start_i + q) % n_seg]);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_cylinder_wall(
    tris: &mut Vec<[DVec3; 3]>,
    cx: f64,
    cy: f64,
    r: f64,
    z_bot: f64,
    z_top: f64,
    n_seg: usize,
    is_internal: bool,
) {
    for i in 0..n_seg {
        let t0 = (i as f64) * TAU / (n_seg as f64);
        let t1 = ((i + 1) % n_seg) as f64 * TAU / (n_seg as f64);
        let b0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z_bot);
        let b1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z_bot);
        let u0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z_top);
        let u1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z_top);
        if is_internal {
            push_quad(tris, b0, u0, u1, b1);
        } else {
            push_quad(tris, b0, b1, u1, u0);
        }
    }
}

fn push_circle_cap(
    tris: &mut Vec<[DVec3; 3]>,
    cx: f64,
    cy: f64,
    r: f64,
    z: f64,
    n_seg: usize,
    up: bool,
) {
    let center = DVec3::new(cx, cy, z);
    for i in 0..n_seg {
        let t0 = (i as f64) * TAU / (n_seg as f64);
        let t1 = ((i + 1) % n_seg) as f64 * TAU / (n_seg as f64);
        let p0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z);
        let p1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z);
        if up {
            tris.push([center, p0, p1]);
        } else {
            tris.push([center, p1, p0]);
        }
    }
}

/// Watertight STL plate `[0..80] x [0..40] x [0..16]` with an `8.0 mm` through-hole at `(20, 20)`
/// and a `16.0 mm` external boss at `(60, 20)` rising to `Z = 24`.
fn build_hole_and_boss_plate_stl() -> Vec<u8> {
    let mut tris = Vec::new();
    let n = 48usize;
    // Left half [0..40] x [0..40]: D=8 through-hole at (20, 20)
    push_rect_with_circle_ring(
        &mut tris, 0.0, 40.0, 0.0, 40.0, 16.0, 20.0, 20.0, 4.0, n, true,
    );
    push_rect_with_circle_ring(
        &mut tris, 0.0, 40.0, 0.0, 40.0, 0.0, 20.0, 20.0, 4.0, n, false,
    );
    push_cylinder_wall(&mut tris, 20.0, 20.0, 4.0, 0.0, 16.0, n, true);

    // Right half [40..80] x [0..40]: D=16 external boss at (60, 20), Z=[16..24]
    push_rect_with_circle_ring(
        &mut tris, 40.0, 80.0, 0.0, 40.0, 16.0, 60.0, 20.0, 8.0, n, true,
    );
    push_cylinder_wall(&mut tris, 60.0, 20.0, 8.0, 16.0, 24.0, n, false);
    push_circle_cap(&mut tris, 60.0, 20.0, 8.0, 24.0, n, true);
    push_quad(
        &mut tris,
        DVec3::new(40.0, 0.0, 0.0),
        DVec3::new(40.0, 40.0, 0.0),
        DVec3::new(80.0, 40.0, 0.0),
        DVec3::new(80.0, 0.0, 0.0),
    );

    // Outer perimeter walls
    for (xa, xb) in [(0.0, 40.0), (40.0, 80.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 0.0, 0.0),
            DVec3::new(xb, 0.0, 0.0),
            DVec3::new(xb, 0.0, 16.0),
            DVec3::new(xa, 0.0, 16.0),
        );
    }
    for (xa, xb) in [(80.0, 40.0), (40.0, 0.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 40.0, 0.0),
            DVec3::new(xb, 40.0, 0.0),
            DVec3::new(xb, 40.0, 16.0),
            DVec3::new(xa, 40.0, 16.0),
        );
    }
    push_quad(
        &mut tris,
        DVec3::new(0.0, 40.0, 0.0),
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(0.0, 0.0, 16.0),
        DVec3::new(0.0, 40.0, 16.0),
    );
    push_quad(
        &mut tris,
        DVec3::new(80.0, 0.0, 0.0),
        DVec3::new(80.0, 40.0, 0.0),
        DVec3::new(80.0, 40.0, 16.0),
        DVec3::new(80.0, 0.0, 16.0),
    );
    encode_binary_stl("hole_boss_plate", &tris)
}

fn collect_texts_and_bounds(shapes: &[egui::epaint::ClippedShape]) -> (Vec<String>, egui::Rect) {
    fn visit(shape: &egui::Shape, out: &mut Vec<String>, bounds: &mut egui::Rect) {
        match shape {
            egui::Shape::Text(ts) => {
                out.push(ts.galley.text().to_string());
                *bounds = bounds.union(ts.visual_bounding_rect());
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, out, bounds);
                }
            }
            _ => {}
        }
    }
    let mut texts = Vec::new();
    let mut bounds = egui::Rect::NOTHING;
    for cs in shapes {
        visit(&cs.shape, &mut texts, &mut bounds);
    }
    (texts, bounds)
}

#[test]
fn entity_inspector_exposes_segmented_stl_features_selected_hole_and_is_stable() {
    let tmp_dir =
        std::env::temp_dir().join(format!("chipcutter_p52_m4_gui_insp_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let stl_path = tmp_dir.join("hole_boss_plate.stl");
    std::fs::write(&stl_path, build_hole_and_boss_plate_stl()).unwrap();

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let doc = app
        .import_mesh_headless(&stl_path, Some(MeshUnitKind::Millimeter))
        .expect("prismatic STL import must succeed");

    let hole_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    radius_mm,
                    ..
                } if (radius_mm * 2.0 - 8.0).abs() < 0.05
            )
        })
        .expect("STL must expose internal 8mm cylindrical hole")
        .id;

    app.set_inspector_focus(InspectorFocus::CadEntity);
    app.set_selected_pick_target_headless(Some(PickTarget::Face(hole_fid)));

    let mut settled_bounds: Option<egui::Rect> = None;
    let mut last_joined = String::new();
    for frame in 0..10 {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(460.0, 920.0),
                )),
                time: Some(0.1 + frame as f64 * 0.016),
                ..Default::default()
            },
            |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Inspector);
            },
        );
        out.textures_delta.clear();
        let (texts, bounds) = collect_texts_and_bounds(&out.shapes);
        if frame == 9 {
            for t in &texts {
                for &ch in &BANNED_GLYPHS {
                    assert!(
                        !t.contains(ch),
                        "Entity Inspector rendered banned glyph '{ch}' in '{t}'"
                    );
                }
            }
            last_joined = texts.join("\n");
        }
        if frame >= 2 {
            if let Some(base) = settled_bounds {
                assert!(
                    (bounds.width() - base.width()).abs() <= 1.0
                        && (bounds.height() - base.height()).abs() <= 1.0,
                    "Entity Inspector drifted on frame {frame}: {:?} vs {:?}",
                    bounds.size(),
                    base.size()
                );
            } else {
                settled_bounds = Some(bounds);
            }
        }
    }

    for expected in [
        "Extracted 2.5D Features",
        "Planar Faces:",
        "Internal Holes:",
        "External Bosses:",
        "Selectable Edges:",
        "8.00",
        "16.00",
        &format!("Face #{}", hole_fid.0),
    ] {
        assert!(
            last_joined.contains(expected),
            "Entity Inspector missing '{expected}' in:\n{last_joined}"
        );
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
