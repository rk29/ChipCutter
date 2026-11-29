//! Pure read-only GPU storage-buffer snapshots (`GpuStockBufferSnapshot`) exposing immutable
//! `Arc<wgpu::Buffer>` handles and grid metadata for `Heightfield`, `Cylindrical`, and `TriDexel`
//! stock states without any viewport shaders, surface-extraction quads, or presentation color state.

use std::sync::Arc;

use wgpu::util::DeviceExt as _;

use crate::{
    backend::SimulatedStock,
    tridexel::{FlatDexelSpan, INLINE_DEXEL_SLOTS, TriDexelStock},
    types::{Axis3, RotaryStockSpec},
};

use super::context::GpuSimContext;

/// Read-only GPU storage-buffer snapshot & grid metadata for a 2.5D Heightfield stock.
#[derive(Clone)]
pub struct GpuHeightfieldBuffers {
    pub nx: u32,
    pub ny: u32,
    pub origin_wcs: [f32; 3],
    pub dx_mm: f32,
    pub dy_mm: f32,
    pub has_target: bool,
    pub z_stock_buf: Arc<wgpu::Buffer>,
    pub z_bottom_buf: Arc<wgpu::Buffer>,
    pub z_target_buf: Arc<wgpu::Buffer>,
    pub last_op_buf: Arc<wgpu::Buffer>,
}

impl std::fmt::Debug for GpuHeightfieldBuffers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuHeightfieldBuffers")
            .field("nx", &self.nx)
            .field("ny", &self.ny)
            .field("has_target", &self.has_target)
            .finish()
    }
}

/// Read-only GPU storage-buffer snapshot & grid metadata for a 4th-Axis Cylindrical stock.
#[derive(Clone)]
pub struct GpuCylindricalBuffers {
    pub nu: u32,
    pub ntheta: u32,
    pub rotary: RotaryStockSpec,
    pub u_min: f64,
    pub u_max: f64,
    pub du: f64,
    pub dtheta: f64,
    pub has_target: bool,
    pub r_stock_buf: Arc<wgpu::Buffer>,
    pub r_target_buf: Arc<wgpu::Buffer>,
    pub last_op_buf: Arc<wgpu::Buffer>,
}

impl std::fmt::Debug for GpuCylindricalBuffers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuCylindricalBuffers")
            .field("nu", &self.nu)
            .field("ntheta", &self.ntheta)
            .field("has_target", &self.has_target)
            .finish()
    }
}

/// Maximum spans per single overflow ray handled natively on the GPU via branchless 8-step
/// unrolled binary search in `tridexel_emit.wgsl` (`2^8 = 256` disjoint solid intervals per ray).
pub const MAX_GPU_OVERFLOW_SPANS_PER_RAY: usize = 256;

/// Sentinel offset written into `ov_offsets_buf` for rays without a GPU overflow table entry.
pub const GPU_OVERFLOW_OFFSET_NONE: u32 = u32::MAX;

/// Bitmask flag in `GpuTriDexelBuffers::ov_flags` indicating machined stock has GPU overflow spans.
pub const GPU_OV_FLAG_MACHINED: u32 = 1;
/// Bitmask flag in `GpuTriDexelBuffers::ov_flags` indicating target stock has GPU overflow spans.
pub const GPU_OV_FLAG_TARGET: u32 = 2;

/// Packs all CPU-side `overflow` ray span lists from machined `stock` (and optional `target`)
/// into contiguous read-only GPU storage buffers (`ov_offsets_buf`, `ov_spans_buf`) so
/// `tridexel_emit.wgsl` resolves exact 3-axis majority-vote occupancy, dual-vertex snapping,
/// smooth normals, and `ErrorHeatmap` natively on GPU for multi-span rays (`> INLINE_DEXEL_SLOTS`).
///
/// Returns `(ov_flags, extra_machined_spans, ov_offsets_buf, ov_spans_buf, needs_cpu_fallback)`.
pub(crate) fn build_tridexel_overflow_gpu_buffers(
    device: &wgpu::Device,
    plane_ray_offsets: [usize; 3],
    total_rays: usize,
    stock: &TriDexelStock,
    target: Option<&TriDexelStock>,
) -> (u32, u32, Arc<wgpu::Buffer>, Arc<wgpu::Buffer>, bool) {
    let has_m_ov = stock.planes.iter().any(|p| !p.overflow.is_empty());
    let has_t_ov = target.is_some_and(|t| t.planes.iter().any(|p| !p.overflow.is_empty()));
    let mut ov_flags = 0u32;
    if has_m_ov {
        ov_flags |= GPU_OV_FLAG_MACHINED;
    }
    if has_t_ov {
        ov_flags |= GPU_OV_FLAG_TARGET;
    }

    if ov_flags == 0 {
        let dummy_off = [GPU_OVERFLOW_OFFSET_NONE; 4];
        let dummy_spans = [FlatDexelSpan::ZERO];
        return (
            0,
            0,
            Arc::new(
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("chip_td_ov_offsets_dummy"),
                    contents: bytemuck::cast_slice(&dummy_off),
                    usage: wgpu::BufferUsages::STORAGE,
                }),
            ),
            Arc::new(
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("chip_td_ov_spans_dummy"),
                    contents: bytemuck::cast_slice(&dummy_spans),
                    usage: wgpu::BufferUsages::STORAGE,
                }),
            ),
            false,
        );
    }

    let off_len = if has_t_ov { total_rays * 2 } else { total_rays };
    let mut ov_offsets = vec![GPU_OVERFLOW_OFFSET_NONE; off_len.max(1)];
    let mut ov_spans: Vec<FlatDexelSpan> = Vec::new();
    let mut extra_machined_spans: usize = 0;
    let mut needs_cpu_fallback = false;

    if has_m_ov {
        for axis in Axis3::ALL {
            let plane = stock.plane(axis);
            let ray_base = plane_ray_offsets[axis.index()];
            let origin_w = plane.origin_w_mm;
            for (&local_r, spans) in &plane.overflow {
                if spans.len() > MAX_GPU_OVERFLOW_SPANS_PER_RAY {
                    needs_cpu_fallback = true;
                    continue;
                }
                let global_r = ray_base + local_r as usize;
                if global_r < total_rays {
                    ov_offsets[global_r] = ov_spans.len() as u32;
                    for &s in spans {
                        ov_spans.push(FlatDexelSpan::from_wcs(s, origin_w));
                    }
                    extra_machined_spans = extra_machined_spans
                        .saturating_add(spans.len().saturating_sub(INLINE_DEXEL_SLOTS));
                }
            }
        }
    }

    if let Some(tgt) = target
        && has_t_ov
    {
        for axis in Axis3::ALL {
            let plane = tgt.plane(axis);
            let ray_base = plane_ray_offsets[axis.index()];
            let origin_w = plane.origin_w_mm;
            for (&local_r, spans) in &plane.overflow {
                if spans.len() > MAX_GPU_OVERFLOW_SPANS_PER_RAY {
                    continue;
                }
                let global_r = ray_base + local_r as usize;
                if global_r < total_rays {
                    ov_offsets[total_rays + global_r] = ov_spans.len() as u32;
                    for &s in spans {
                        ov_spans.push(FlatDexelSpan::from_wcs(s, origin_w));
                    }
                }
            }
        }
    }

    if ov_spans.is_empty() {
        ov_spans.push(FlatDexelSpan::ZERO);
    }

    let ov_offsets_buf = Arc::new(
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("chip_td_ov_offsets"),
            contents: bytemuck::cast_slice(&ov_offsets),
            usage: wgpu::BufferUsages::STORAGE,
        }),
    );
    let ov_spans_buf = Arc::new(
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("chip_td_ov_spans"),
            contents: bytemuck::cast_slice(&ov_spans),
            usage: wgpu::BufferUsages::STORAGE,
        }),
    );

    (
        ov_flags,
        extra_machined_spans.min(u32::MAX as usize) as u32,
        ov_offsets_buf,
        ov_spans_buf,
        needs_cpu_fallback,
    )
}

/// CPU-side Tri-Dexel state retained ONLY when a ray exceeds [`MAX_GPU_OVERFLOW_SPANS_PER_RAY`]
/// spans (normally `None` because overflow rays up to 256 spans render natively on GPU).
#[derive(Debug, Clone)]
pub struct TriDexelOverflowData {
    pub stock: TriDexelStock,
    pub target: Option<TriDexelStock>,
}

/// Read-only GPU storage-buffer snapshot & grid metadata for a 3D Tri-Dexel stock.
#[derive(Clone)]
pub struct GpuTriDexelBuffers {
    pub dims: [u32; 3],
    pub origin_wcs: [f32; 3],
    pub pitch_mm: [f32; 3],
    pub plane_ray_offsets: [u32; 3],
    pub total_rays: u32,
    pub has_target: bool,
    pub m_slots_buf: Arc<wgpu::Buffer>,
    pub m_counts_buf: Arc<wgpu::Buffer>,
    pub t_slots_buf: Arc<wgpu::Buffer>,
    pub t_counts_buf: Arc<wgpu::Buffer>,
    /// Bitmask of active GPU overflow CSR tables (`bit 0` = machined, `bit 1` = target).
    pub ov_flags: u32,
    /// Additional machined spans beyond `INLINE_DEXEL_SLOTS` across GPU overflow rays.
    pub extra_ov_spans: u32,
    /// Per-ray start offset into `ov_spans_buf` (`GPU_OVERFLOW_OFFSET_NONE` if inline).
    pub ov_offsets_buf: Arc<wgpu::Buffer>,
    /// Contiguous packed `FlatDexelSpan` pool for all GPU overflow rays (`<= 256` spans/ray).
    pub ov_spans_buf: Arc<wgpu::Buffer>,
    /// Present ONLY when a ray exceeds [`MAX_GPU_OVERFLOW_SPANS_PER_RAY`] spans.
    pub overflow_data: Option<Arc<TriDexelOverflowData>>,
}

impl std::fmt::Debug for GpuTriDexelBuffers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuTriDexelBuffers")
            .field("dims", &self.dims)
            .field("total_rays", &self.total_rays)
            .field("has_target", &self.has_target)
            .field("has_overflow_data", &self.overflow_data.is_some())
            .finish()
    }
}

/// Polymorphic read-only GPU storage-buffer snapshot published by [`super::WgpuComputeBackend`]
/// (or uploaded from a CPU [`SimulatedStock`]) for downstream presentation/inspection layers.
#[derive(Debug, Clone)]
pub enum GpuStockBufferSnapshot {
    Heightfield(GpuHeightfieldBuffers),
    Cylindrical(GpuCylindricalBuffers),
    TriDexel(GpuTriDexelBuffers),
}

impl GpuStockBufferSnapshot {
    /// Uploads flat stock buffers from a CPU [`SimulatedStock`] snapshot directly onto `ctx`'s
    /// `wgpu::Device` without performing any CPU mesh tessellation or surface-emission compute.
    pub fn from_simulated_stock(
        ctx: &GpuSimContext,
        stock: &SimulatedStock,
        target_tridexel: Option<&TriDexelStock>,
    ) -> Arc<Self> {
        let device = ctx.device();
        match stock {
            SimulatedStock::Heightfield(hf) => {
                let z_stock_buf = Arc::new(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("chip_hf_snap_z_stock"),
                        contents: bytemuck::cast_slice(&hf.z_stock),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                ));
                let z_bottom_buf = Arc::new(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("chip_hf_snap_z_bottom"),
                        contents: bytemuck::cast_slice(&hf.z_bottom),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                ));
                let z_target_buf = Arc::new(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("chip_hf_snap_z_target"),
                        contents: bytemuck::cast_slice(&hf.z_target),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                ));
                let last_op_buf = Arc::new(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("chip_hf_snap_last_op"),
                        contents: bytemuck::cast_slice(&hf.last_op_idx),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                ));
                let has_target = hf.z_target.iter().any(|z| z.is_finite());
                Arc::new(Self::Heightfield(GpuHeightfieldBuffers {
                    nx: hf.nx as u32,
                    ny: hf.ny as u32,
                    origin_wcs: [
                        hf.origin_wcs.x as f32,
                        hf.origin_wcs.y as f32,
                        hf.origin_wcs.z as f32,
                    ],
                    dx_mm: hf.dx_mm as f32,
                    dy_mm: hf.dy_mm as f32,
                    has_target,
                    z_stock_buf,
                    z_bottom_buf,
                    z_target_buf,
                    last_op_buf,
                }))
            }
            SimulatedStock::Cylindrical(cyl) => {
                let r_stock_buf = Arc::new(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("chip_cyl_snap_r_stock"),
                        contents: bytemuck::cast_slice(&cyl.r_stock),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                ));
                let r_target_buf = Arc::new(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("chip_cyl_snap_r_target"),
                        contents: bytemuck::cast_slice(&cyl.r_target),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                ));
                let last_op_buf = Arc::new(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("chip_cyl_snap_last_op"),
                        contents: bytemuck::cast_slice(&cyl.last_op_idx),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                ));
                let has_target = cyl.r_target.iter().any(|&r| r >= 0.0 && r.is_finite());
                Arc::new(Self::Cylindrical(GpuCylindricalBuffers {
                    nu: cyl.nu as u32,
                    ntheta: cyl.ntheta as u32,
                    rotary: cyl.rotary,
                    u_min: cyl.u_min,
                    u_max: cyl.u_max,
                    du: cyl.du,
                    dtheta: cyl.dtheta,
                    has_target,
                    r_stock_buf,
                    r_target_buf,
                    last_op_buf,
                }))
            }
            SimulatedStock::TriDexel(td) => {
                let rx = td.planes[0].ray_count();
                let ry = td.planes[1].ray_count();
                let rz = td.planes[2].ray_count();
                let plane_ray_offsets = [0u32, rx as u32, (rx + ry) as u32];
                let total_rays = rx + ry + rz;
                let total_slots = total_rays * INLINE_DEXEL_SLOTS;

                let mut all_m_slots = Vec::with_capacity(total_slots.max(1));
                let mut all_m_counts = Vec::with_capacity(total_rays.max(1));
                for axis in Axis3::ALL {
                    let p = td.plane(axis);
                    all_m_slots.extend_from_slice(&p.slots);
                    all_m_counts.extend_from_slice(&p.counts);
                }
                if all_m_slots.is_empty() {
                    all_m_slots.push(FlatDexelSpan::ZERO);
                }
                if all_m_counts.is_empty() {
                    all_m_counts.push(0);
                }

                let m_slots_buf = Arc::new(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("chip_td_snap_m_slots"),
                        contents: bytemuck::cast_slice(&all_m_slots),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                ));
                let m_counts_buf = Arc::new(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("chip_td_snap_m_counts"),
                        contents: bytemuck::cast_slice(&all_m_counts),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                ));

                let has_target = target_tridexel.is_some();
                let (t_slots_buf, t_counts_buf) = if let Some(tgt) = target_tridexel {
                    let mut all_t_slots = Vec::with_capacity(total_slots.max(1));
                    let mut all_t_counts = Vec::with_capacity(total_rays.max(1));
                    for axis in Axis3::ALL {
                        let p = tgt.plane(axis);
                        all_t_slots.extend_from_slice(&p.slots);
                        all_t_counts.extend_from_slice(&p.counts);
                    }
                    if all_t_slots.is_empty() {
                        all_t_slots.push(FlatDexelSpan::ZERO);
                    }
                    if all_t_counts.is_empty() {
                        all_t_counts.push(0);
                    }
                    (
                        Arc::new(
                            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("chip_td_snap_t_slots"),
                                contents: bytemuck::cast_slice(&all_t_slots),
                                usage: wgpu::BufferUsages::STORAGE,
                            }),
                        ),
                        Arc::new(
                            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("chip_td_snap_t_counts"),
                                contents: bytemuck::cast_slice(&all_t_counts),
                                usage: wgpu::BufferUsages::STORAGE,
                            }),
                        ),
                    )
                } else {
                    let dummy_slots = [FlatDexelSpan::ZERO];
                    let dummy_counts = [0u32; 4];
                    (
                        Arc::new(
                            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("chip_td_snap_dummy_t_slots"),
                                contents: bytemuck::cast_slice(&dummy_slots),
                                usage: wgpu::BufferUsages::STORAGE,
                            }),
                        ),
                        Arc::new(
                            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("chip_td_snap_dummy_t_counts"),
                                contents: bytemuck::cast_slice(&dummy_counts),
                                usage: wgpu::BufferUsages::STORAGE,
                            }),
                        ),
                    )
                };

                let plane_ray_offsets_usize = [
                    plane_ray_offsets[0] as usize,
                    plane_ray_offsets[1] as usize,
                    plane_ray_offsets[2] as usize,
                ];
                let (ov_flags, extra_ov_spans, ov_offsets_buf, ov_spans_buf, needs_cpu_fallback) =
                    build_tridexel_overflow_gpu_buffers(
                        device,
                        plane_ray_offsets_usize,
                        total_rays,
                        td,
                        target_tridexel,
                    );
                let overflow_data = needs_cpu_fallback.then(|| {
                    Arc::new(TriDexelOverflowData {
                        stock: (**td).clone(),
                        target: target_tridexel.cloned(),
                    })
                });

                Arc::new(Self::TriDexel(GpuTriDexelBuffers {
                    dims: [td.dims[0] as u32, td.dims[1] as u32, td.dims[2] as u32],
                    origin_wcs: [
                        td.origin_wcs.x as f32,
                        td.origin_wcs.y as f32,
                        td.origin_wcs.z as f32,
                    ],
                    pitch_mm: [
                        td.pitch_mm.x as f32,
                        td.pitch_mm.y as f32,
                        td.pitch_mm.z as f32,
                    ],
                    plane_ray_offsets,
                    total_rays: total_rays as u32,
                    has_target,
                    m_slots_buf,
                    m_counts_buf,
                    t_slots_buf,
                    t_counts_buf,
                    ov_flags,
                    extra_ov_spans,
                    ov_offsets_buf,
                    ov_spans_buf,
                    overflow_data,
                }))
            }
        }
    }

    /// Returns `true` if target comparison data is present on the GPU.
    #[inline]
    pub const fn has_target(&self) -> bool {
        match self {
            Self::Heightfield(h) => h.has_target,
            Self::Cylindrical(c) => c.has_target,
            Self::TriDexel(t) => t.has_target,
        }
    }
}
