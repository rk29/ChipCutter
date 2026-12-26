//! Domain-specific clearance helpers for fixture/keep-out avoidance negative unit tests.

#[cfg(test)]
use chip_cam::{GeneratedToolpath, SegmentMotion3D};

/// Counts non-rapid segments that sample within `min_clearance_mm` of rectangle `[rx0, ry0, rx1, ry1]`.
#[cfg(test)]
pub(super) fn count_cutting_samples_within_rect_clearance(
    tp: &GeneratedToolpath,
    rect: [f64; 4],
    min_clearance_mm: f64,
) -> usize {
    let [rx0, ry0, rx1, ry1] = rect;
    let mut hits = 0usize;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        let len = seg.length_mm();
        let steps = ((len / 0.25).ceil() as usize).clamp(2, 64);
        for k in 0..=steps {
            let p = seg.sample_point(k as f64 / steps as f64);
            let dx = (rx0 - p.x).max(0.0).max(p.x - rx1);
            let dy = (ry0 - p.y).max(0.0).max(p.y - ry1);
            if dx.hypot(dy) < min_clearance_mm {
                hits += 1;
                break;
            }
        }
    }
    hits
}
