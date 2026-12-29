#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_math::DisplayUnit;
use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

use crate::{
    RadialCutterProfile,
    backend::{SimStockBackend, SimulatedStock},
    gpu::WgpuComputeBackend,
    types::{SimResolution, StockShapeSpec, SweepMotion},
};

use super::*;

fn flat_endmill_spec(diam_mm: f64) -> SweepToolSpec {
    let tool = Tool {
        id: ToolId("test_flat".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "Test Flat".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Mist,
        stickout_length_mm: 24.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: diam_mm,
            flute_length_mm: 20.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: diam_mm,
            flutes: 3,
        },
        presets: Vec::new(),
    };
    SweepToolSpec {
        profile: RadialCutterProfile::from_tool(&tool),
        is_flat_endmill: true,
    }
}

#[test]
fn gpu_tridexel_self_test_passes_on_active_adapter() {
    let Some(ctx) = GpuSimContext::shared_headless() else {
        return;
    };
    assert_eq!(ctx.verify_tridexel_pipeline(), Ok(()));
}

#[test]
fn gpu_tridexel_shared_rebind_survives_off_stock_reallocation_batch() {
    let Some(ctx) = GpuSimContext::shared_headless() else {
        return;
    };
    let stock = TriDexelStock::from_stock_spec(
        &StockShapeSpec::Box {
            aabb_wcs: Aabb3::new(DVec3::ZERO, DVec3::new(20.0, 20.0, 10.0)),
        },
        SimResolution::Standard,
    )
    .unwrap();
    let init_vol = stock.compute_volume_mm3();
    let mut backend = WgpuComputeBackend::new(ctx, SimulatedStock::TriDexel(Box::new(stock)), None);
    let profiles = [flat_endmill_spec(6.0)];

    // Batch 1: >128 off-stock chords force `chords_buf` reallocation while `!active_planes.any()`.
    let off_stock_chords: Vec<SweepChord> = (0..160)
        .map(|i| SweepChord {
            motion: SweepMotion::Linear {
                p0: DVec3::new(200.0 + f64::from(i), 200.0, 50.0),
                p1: DVec3::new(201.0 + f64::from(i), 200.0, 50.0),
                rotary_deg_0: 0.0,
                rotary_deg_1: 0.0,
            },
            op_idx: 1,
            profile_idx: 0,
            is_rapid: true,
            verify_tol: StockVerifyTolerances::default(),
        })
        .collect();
    let out_off = backend.sweep_batch(&off_stock_chords, &profiles, true);
    assert!(!out_off.mutated);

    // Batch 2: single cutting chord fits in the reallocated `chords_buf` (`reallocated == false`);
    // plane bind groups MUST still be rebound to the new `chords_buf` so this cut mutates stock!
    let cut_chord = [SweepChord {
        motion: SweepMotion::Linear {
            p0: DVec3::new(-2.0, 10.0, 5.0),
            p1: DVec3::new(22.0, 10.0, 5.0),
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 1,
        profile_idx: 0,
        is_rapid: false,
        verify_tol: StockVerifyTolerances::default(),
    }];
    let out_cut = backend.sweep_batch(&cut_chord, &profiles, true);
    assert!(
        out_cut.mutated,
        "cutting batch after off-stock chords_buf reallocation must mutate stock (stale bind group regression)"
    );
    let after_vol = backend.compute_volume_mm3();
    assert!(
        after_vol < init_vol - 400.0,
        "expected substantial volume removal after rebind, init={init_vol:.2}, after={after_vol:.2}"
    );
}
