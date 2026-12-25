use std::hash::{Hash as _, Hasher as _};

use chip_cad::{CadDocument, PickTarget};
use chip_cam::{BoundaryPreviewOverlay, ResolvedStockGeometry};
use chip_math::{DVec3, DisplayUnit, RigidFrame3};
use chip_sketch::SketchPickHit;
use wgpu::util::DeviceExt as _;

#[cfg(feature = "gpu-compute")]
use super::sim_gpu_render::SimGpuStockRenderer;
use super::{
    gizmos::{build_edge_and_scene_instances, build_part_transform_gizmo_instances},
    gpu_types::{
        COLOR_FORMAT, DEPTH_FORMAT, EdgeInstanceGpu, FrameTargets, GrowableGpuBuffer,
        GrowableSimIndexedMeshGpu, OverlayVertexGpu, SAMPLE_COUNT, SimVertexGpu, SolidVertexGpu,
        UploadedCadGpu, UploadedToolpathsGpu, ViewportUniformsGpu,
    },
    highlight::{HighlightState, SimStockRenderSource, adaptive_grid_steps, dmat4_to_f32_2d},
    scene_builders::{build_fixture_shaded_mesh, compute_fixture_gpu_signature},
    toolpath_instances::{build_toolpath_gpu_instances, compute_toolpath_gpu_signature},
};
use crate::camera::CadCamera;

/// Per-renderer GPU buffer upload/rebuild counters exposed to tests for zero-thrash verification.
#[cfg(test)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ViewportCacheStats {
    pub cad_uploads: u64,
    pub face_state_uploads: u64,
    pub fixture_uploads: u64,
    pub scene_edges_rebuilds: u64,
    pub toolpath_uploads: u64,
}

/// 4x MSAA `wgpu` 3D CAD/CAM viewport renderer shared by `egui` and headless tests.
pub struct ViewportRenderer {
    bgl: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer,
    face_state_buf: wgpu::Buffer,
    face_state_capacity: usize,
    bind_group: wgpu::BindGroup,
    bg_pipeline: wgpu::RenderPipeline,
    solid_pipeline: wgpu::RenderPipeline,
    solid_ghost_pipeline: wgpu::RenderPipeline,
    overlay_pipeline: wgpu::RenderPipeline,
    gizmo_overlay_pipeline: wgpu::RenderPipeline,
    fixture_pipeline: wgpu::RenderPipeline,
    edge_pipeline: wgpu::RenderPipeline,
    gizmo_edge_pipeline: wgpu::RenderPipeline,
    sim_stock_pipeline: wgpu::RenderPipeline,
    sim_tool_pipeline: wgpu::RenderPipeline,
    #[cfg(feature = "gpu-compute")]
    sim_gpu_stock: SimGpuStockRenderer,
    targets: Option<FrameTargets>,
    egui_tex_id: Option<egui::TextureId>,
    uploaded_cad: Option<UploadedCadGpu>,
    uploaded_toolpaths: Option<UploadedToolpathsGpu>,
    uploaded_sim_stock: GrowableSimIndexedMeshGpu,
    uploaded_sim_tool: GrowableSimIndexedMeshGpu,
    uploaded_fixtures: GrowableSimIndexedMeshGpu,
    uploaded_fixtures_sig: Option<u64>,
    uploaded_face_states_sig: Option<u64>,
    cached_hov_face: u32,
    uploaded_scene_edges_sig: Option<u64>,
    overlay_buf: GrowableGpuBuffer,
    edge_buf: GrowableGpuBuffer,
    gizmo_overlay_buf: GrowableGpuBuffer,
    gizmo_edge_buf: GrowableGpuBuffer,
    #[cfg(test)]
    cache_stats: ViewportCacheStats,
}

impl ViewportRenderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("chip_viewport_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders.wgsl").into()),
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chip_vp_uniforms"),
            size: std::mem::size_of::<ViewportUniformsGpu>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let face_state_capacity = 256usize;
        let face_state_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chip_vp_face_states"),
            size: (face_state_capacity * std::mem::size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("chip_vp_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let bind_group = create_vp_bind_group(device, &bgl, &uniform_buf, &face_state_buf);

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("chip_vp_layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        let multisample = wgpu::MultisampleState {
            count: SAMPLE_COUNT,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };

        let bg_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("chip_bg_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_background"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_background"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let solid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("chip_solid_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_solid"),
                buffers: &[Some(SolidVertexGpu::layout())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_solid"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let solid_ghost_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("chip_solid_ghost_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_solid"),
                buffers: &[Some(SolidVertexGpu::layout())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_solid"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let make_overlay_pipeline = |label: &str, depth_compare: wgpu::CompareFunction| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_overlay"),
                    buffers: &[Some(OverlayVertexGpu::layout())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(depth_compare),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample,
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_overlay"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let overlay_pipeline =
            make_overlay_pipeline("chip_overlay_pipeline", wgpu::CompareFunction::LessEqual);
        let gizmo_overlay_pipeline =
            make_overlay_pipeline("chip_gizmo_overlay_pipeline", wgpu::CompareFunction::Always);

        let fixture_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("chip_fixture_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_fixture"),
                buffers: &[Some(SimVertexGpu::layout())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sim_mesh"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let make_edge_pipeline = |label: &str, depth_compare: wgpu::CompareFunction| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_edge"),
                    buffers: &[Some(EdgeInstanceGpu::layout())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(depth_compare),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample,
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_edge"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let edge_pipeline =
            make_edge_pipeline("chip_edge_pipeline", wgpu::CompareFunction::LessEqual);
        let gizmo_edge_pipeline =
            make_edge_pipeline("chip_gizmo_edge_pipeline", wgpu::CompareFunction::Always);

        let sim_stock_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("chip_sim_stock_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_sim_stock"),
                buffers: &[Some(SimVertexGpu::layout())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sim_mesh"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let sim_tool_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("chip_sim_tool_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_sim_tool"),
                buffers: &[Some(SimVertexGpu::layout())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sim_mesh"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        #[cfg(feature = "gpu-compute")]
        let sim_gpu_stock = SimGpuStockRenderer::new(device, &shader, &bgl);

        Self {
            bgl,
            uniform_buf,
            face_state_buf,
            face_state_capacity,
            bind_group,
            bg_pipeline,
            solid_pipeline,
            solid_ghost_pipeline,
            overlay_pipeline,
            gizmo_overlay_pipeline,
            fixture_pipeline,
            edge_pipeline,
            gizmo_edge_pipeline,
            sim_stock_pipeline,
            sim_tool_pipeline,
            #[cfg(feature = "gpu-compute")]
            sim_gpu_stock,
            targets: None,
            egui_tex_id: None,
            uploaded_cad: None,
            uploaded_toolpaths: None,
            uploaded_sim_stock: GrowableSimIndexedMeshGpu::new(
                "chip_sim_stock_vbuf",
                "chip_sim_stock_ibuf",
            ),
            uploaded_sim_tool: GrowableSimIndexedMeshGpu::new(
                "chip_sim_tool_vbuf",
                "chip_sim_tool_ibuf",
            ),
            uploaded_fixtures: GrowableSimIndexedMeshGpu::new(
                "chip_fixtures_vbuf",
                "chip_fixtures_ibuf",
            ),
            uploaded_fixtures_sig: None,
            uploaded_face_states_sig: None,
            cached_hov_face: u32::MAX,
            uploaded_scene_edges_sig: None,
            overlay_buf: GrowableGpuBuffer::new("chip_overlay_tris", wgpu::BufferUsages::VERTEX),
            edge_buf: GrowableGpuBuffer::new("chip_edge_instances", wgpu::BufferUsages::VERTEX),
            gizmo_overlay_buf: GrowableGpuBuffer::new(
                "chip_gizmo_overlay_tris",
                wgpu::BufferUsages::VERTEX,
            ),
            gizmo_edge_buf: GrowableGpuBuffer::new(
                "chip_gizmo_edge_instances",
                wgpu::BufferUsages::VERTEX,
            ),
            #[cfg(test)]
            cache_stats: ViewportCacheStats::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn cache_stats(&self) -> ViewportCacheStats {
        self.cache_stats
    }

    /// Clears all per-document cached GPU buffers and revision keys so switching or closing
    /// project tabs can never alias or flash stale CAD, toolpath, fixture, simulation, or
    /// face-state geometry from another tab.
    pub(crate) fn invalidate_scene_caches(&mut self) {
        self.uploaded_cad = None;
        self.uploaded_toolpaths = None;
        self.uploaded_sim_stock.clear();
        self.uploaded_sim_tool.clear();
        self.uploaded_fixtures.clear();
        self.uploaded_fixtures_sig = None;
        self.uploaded_face_states_sig = None;
        self.cached_hov_face = u32::MAX;
        self.uploaded_scene_edges_sig = None;
        self.overlay_buf.clear();
        self.edge_buf.clear();
        self.gizmo_overlay_buf.clear();
        self.gizmo_edge_buf.clear();
    }

    #[cfg(test)]
    pub(crate) fn has_cached_scene_state(&self) -> bool {
        self.uploaded_cad.is_some()
            || self.uploaded_toolpaths.is_some()
            || self.uploaded_sim_stock.uploaded_revision().is_some()
            || self.uploaded_sim_tool.uploaded_revision().is_some()
            || self.uploaded_fixtures.uploaded_revision().is_some()
            || self.uploaded_fixtures_sig.is_some()
            || self.uploaded_face_states_sig.is_some()
            || self.uploaded_scene_edges_sig.is_some()
    }

    pub fn render_for_egui(
        &mut self,
        render_state: &egui_wgpu::RenderState,
        size_px: [u32; 2],
        camera: &CadCamera,
        doc: Option<(&CadDocument, u64)>,
        highlight: &HighlightState,
        display_unit: DisplayUnit,
    ) -> egui::TextureId {
        let w = size_px[0].clamp(2, 4096);
        let h = size_px[1].clamp(2, 4096);
        let needs_recreate = self
            .targets
            .as_ref()
            .is_none_or(|t| t.width != w || t.height != h);

        if needs_recreate {
            let new_targets = FrameTargets::create(&render_state.device, w, h);
            let mut renderer_guard = render_state.renderer.write();
            let tex_id = match self.egui_tex_id {
                Some(existing) => {
                    renderer_guard.update_egui_texture_from_wgpu_texture(
                        &render_state.device,
                        &new_targets.resolved_color_view,
                        wgpu::FilterMode::Linear,
                        existing,
                    );
                    existing
                }
                None => renderer_guard.register_native_texture(
                    &render_state.device,
                    &new_targets.resolved_color_view,
                    wgpu::FilterMode::Linear,
                ),
            };
            self.egui_tex_id = Some(tex_id);
            self.targets = Some(new_targets);
        }

        self.render_internal(
            &render_state.device,
            &render_state.queue,
            camera,
            doc,
            highlight,
            display_unit,
        );

        self.egui_tex_id.unwrap_or(egui::TextureId::Managed(0))
    }

    /// Renders one frame offscreen onto an existing `(wgpu::Device, wgpu::Queue)` without an
    /// `egui_wgpu::RenderState` (lazily reusing the offscreen MSAA/resolve targets across frames).
    pub fn render_offscreen_on_device(
        &mut self,
        gpu: (&wgpu::Device, &wgpu::Queue),
        size_px: [u32; 2],
        camera: &CadCamera,
        doc: Option<(&CadDocument, u64)>,
        highlight: &HighlightState,
        display_unit: DisplayUnit,
    ) {
        let (device, queue) = gpu;
        let w = size_px[0].clamp(2, 4096);
        let h = size_px[1].clamp(2, 4096);
        let needs_recreate = self
            .targets
            .as_ref()
            .is_none_or(|t| t.width != w || t.height != h);
        if needs_recreate {
            self.targets = Some(FrameTargets::create(device, w, h));
        }
        self.render_internal(device, queue, camera, doc, highlight, display_unit);
    }

    fn render_internal(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: &CadCamera,
        doc: Option<(&CadDocument, u64)>,
        highlight: &HighlightState,
        display_unit: DisplayUnit,
    ) {
        let Some(targets) = &self.targets else {
            return;
        };
        let w = targets.width;
        let h = targets.height;

        match doc {
            Some((cad_doc, rev)) => {
                if self
                    .uploaded_cad
                    .as_ref()
                    .is_none_or(|u| u.doc_revision != rev)
                {
                    let verts: Vec<SolidVertexGpu> = cad_doc
                        .render_mesh
                        .vertices
                        .iter()
                        .map(|v| SolidVertexGpu {
                            pos_mm: v.position_mm,
                            normal: v.normal,
                            face_id: v.face_id,
                        })
                        .collect();
                    let vertex_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("chip_cad_solid_vbuf"),
                        contents: bytemuck::cast_slice(&verts),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    let index_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("chip_cad_solid_ibuf"),
                        contents: bytemuck::cast_slice(&cad_doc.render_mesh.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    });
                    self.uploaded_cad = Some(UploadedCadGpu {
                        doc_revision: rev,
                        vertex_buf,
                        index_buf,
                        index_count: cad_doc.render_mesh.indices.len() as u32,
                    });
                    #[cfg(test)]
                    {
                        self.cache_stats.cad_uploads += 1;
                    }
                }
            }
            None => {
                self.uploaded_cad = None;
            }
        }

        // Update face highlight storage buffer only when face highlight state or CAD revision changes
        let doc_rev = doc.map(|(_, rev)| rev);
        let face_states_sig = compute_face_states_signature(doc_rev, highlight);
        let hov_face = if self.uploaded_face_states_sig != Some(face_states_sig) {
            let (hov_face, face_states) = highlight.build_face_states(doc.map(|(d, _)| d));
            if face_states.len() > self.face_state_capacity {
                self.face_state_capacity = face_states.len().next_power_of_two();
                self.face_state_buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("chip_vp_face_states"),
                    size: (self.face_state_capacity * std::mem::size_of::<u32>()) as u64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.bind_group = create_vp_bind_group(
                    device,
                    &self.bgl,
                    &self.uniform_buf,
                    &self.face_state_buf,
                );
            }
            queue.write_buffer(&self.face_state_buf, 0, bytemuck::cast_slice(&face_states));
            self.uploaded_face_states_sig = Some(face_states_sig);
            self.cached_hov_face = hov_face;
            #[cfg(test)]
            {
                self.cache_stats.face_state_uploads += 1;
            }
            hov_face
        } else {
            self.cached_hov_face
        };

        // Sync translucent shaded 3D Workholding Fixtures GPU buffer only when signature changes
        let fix_sig = compute_fixture_gpu_signature(highlight);
        if self.uploaded_fixtures_sig != Some(fix_sig) {
            if highlight.show_fixtures && !highlight.fixture_meshes.is_empty() {
                let (fix_verts, fix_indices) = build_fixture_shaded_mesh(highlight);
                self.uploaded_fixtures.sync(
                    device,
                    queue,
                    Some((fix_sig, fix_verts.as_slice(), fix_indices.as_slice())),
                );
            } else {
                self.uploaded_fixtures.clear();
            }
            self.uploaded_fixtures_sig = Some(fix_sig);
            #[cfg(test)]
            {
                self.cache_stats.fixture_uploads += 1;
            }
        }

        // Build & upload translucent overlay triangles + wireframe/edge/arrow instances ONLY when
        // scene geometry, selection/hover, or gizmo inputs change (zero CPU work or GPU uploads
        // during camera orbit, pan, and zoom!).
        let scene_edges_sig = compute_scene_edges_signature(doc_rev, highlight, camera, fix_sig);
        let need_scene_rebuild = match scene_edges_sig {
            Some(sig) => self.uploaded_scene_edges_sig != Some(sig),
            None => true,
        };
        if need_scene_rebuild {
            let mut overlay_tris = Vec::new();
            let edge_instances = build_edge_and_scene_instances(
                doc.map(|(d, _)| d),
                highlight,
                camera,
                &mut overlay_tris,
            );
            self.overlay_buf.upload_slice(device, queue, &overlay_tris);
            self.edge_buf.upload_slice(device, queue, &edge_instances);
            self.uploaded_scene_edges_sig = scene_edges_sig;
            #[cfg(test)]
            {
                self.cache_stats.scene_edges_rebuilds += 1;
            }
        }

        let (gizmo_overlay_tris, gizmo_edge_instances) =
            build_part_transform_gizmo_instances(highlight, camera);
        self.gizmo_overlay_buf
            .upload_slice(device, queue, &gizmo_overlay_tris);
        self.gizmo_edge_buf
            .upload_slice(device, queue, &gizmo_edge_instances);

        // Update cached Pass #5 GPU-instanced toolpaths only when toolpaths/frame/toggles change!
        let tp_sig = compute_toolpath_gpu_signature(highlight);
        if self
            .uploaded_toolpaths
            .as_ref()
            .is_none_or(|u| u.signature_hash != tp_sig)
        {
            let tp_instances = build_toolpath_gpu_instances(highlight);
            let buf = if tp_instances.is_empty() {
                None
            } else {
                let b = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("chip_toolpath_instances"),
                    contents: bytemuck::cast_slice(&tp_instances),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                Some((b, tp_instances.len() as u32))
            };
            self.uploaded_toolpaths = Some(UploadedToolpathsGpu {
                signature_hash: tp_sig,
                buf,
            });
            #[cfg(test)]
            {
                self.cache_stats.toolpath_uploads += 1;
            }
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("chip_viewport_encoder"),
        });

        // Upload Pass #6 3D machined stock render source & 3D revolved cutter assembly into reusable GPU buffers
        match &highlight.sim_stock_source {
            Some(SimStockRenderSource::CpuMesh { revision, mesh, .. }) => {
                #[cfg(feature = "gpu-compute")]
                self.sim_gpu_stock.clear();
                self.uploaded_sim_stock.sync(
                    device,
                    queue,
                    Some((*revision, mesh.vertices.as_slice(), mesh.indices.as_slice())),
                );
            }
            #[cfg(feature = "gpu-compute")]
            Some(SimStockRenderSource::GpuGrid {
                handle,
                color_mode,
                mesh_skinning,
                ..
            }) => {
                self.uploaded_sim_stock.clear();
                self.sim_gpu_stock.prepare_with_options(
                    device,
                    queue,
                    &mut encoder,
                    handle,
                    chip_sim::SimMeshOptions::new(*color_mode, *mesh_skinning),
                );
            }
            None => {
                #[cfg(feature = "gpu-compute")]
                self.sim_gpu_stock.clear();
                self.uploaded_sim_stock.clear();
            }
        }

        let mut tool_tip_wcs = [0.0_f32; 4];
        if let Some((rev, tool_mesh, tip_wcs)) = &highlight.sim_tool_mesh {
            tool_tip_wcs = [tip_wcs.x as f32, tip_wcs.y as f32, tip_wcs.z as f32, 1.0];
            self.uploaded_sim_tool.sync(
                device,
                queue,
                Some((
                    *rev,
                    tool_mesh.vertices.as_slice(),
                    tool_mesh.indices.as_slice(),
                )),
            );
        } else {
            self.uploaded_sim_tool.clear();
        }

        let (vp, inv_vp, eye, view) = camera.gpu_matrices(w, h);
        let (minor_mm, major_mm) = adaptive_grid_steps(camera, h as f32, display_unit);
        let wcs_l2w = dmat4_to_f32_2d(highlight.wcs_frame.to_dmat4_local_to_world());
        let wcs_w2l = dmat4_to_f32_2d(highlight.wcs_frame.to_dmat4_world_to_local());
        let cad_model = dmat4_to_f32_2d(highlight.cad_world_transform());
        let stock_model_mat = highlight.sim_stock_source.as_ref().map_or_else(
            || highlight.stock_model_wcs_transform(),
            |s| s.stock_model(),
        );
        let stock_model = dmat4_to_f32_2d(stock_model_mat);

        let tok = crate::theme::ThemeTokens::for_theme(highlight.theme);
        let uniforms = ViewportUniformsGpu {
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: inv_vp.to_cols_array_2d(),
            view: view.to_cols_array_2d(),
            wcs_world_to_local: wcs_w2l,
            wcs_local_to_world: wcs_l2w,
            cad_model,
            stock_model,
            camera_pos: [eye.x, eye.y, eye.z, 1.0],
            viewport_and_grid: [w as f32, h as f32, minor_mm, major_mm],
            pick_flags: [
                hov_face,
                u32::from(highlight.ghost_part),
                u32::from(highlight.show_grid),
                u32::from(camera.projection.is_orthographic()),
            ],
            sim_tool_tip_wcs: tool_tip_wcs,
            bg_top_rgb: [
                tok.vp_bg_top_rgb[0],
                tok.vp_bg_top_rgb[1],
                tok.vp_bg_top_rgb[2],
                1.0,
            ],
            bg_bottom_rgb: [
                tok.vp_bg_bottom_rgb[0],
                tok.vp_bg_bottom_rgb[1],
                tok.vp_bg_bottom_rgb[2],
                1.0,
            ],
            grid_rgb_and_scale: [
                tok.vp_grid_rgb[0],
                tok.vp_grid_rgb[1],
                tok.vp_grid_rgb[2],
                tok.vp_grid_alpha_scale,
            ],
        };
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("chip_viewport_msaa_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.msaa_color_view,
                    resolve_target: Some(&targets.resolved_color_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.09,
                            g: 0.10,
                            b: 0.12,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.msaa_depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });

            pass.set_bind_group(0, &self.bind_group, &[]);

            // 1. Studio gradient + active Setup WCS XY grid
            pass.set_pipeline(&self.bg_pipeline);
            pass.draw(0..3, 0..1);

            // 2A / Pass #6A: Shaded 3D Machined Stock Mesh (Direct GPU Grid or CPU Indexed Mesh)
            #[cfg(feature = "gpu-compute")]
            let drew_gpu_stock = self.sim_gpu_stock.draw(&mut pass, &self.sim_stock_pipeline);
            #[cfg(not(feature = "gpu-compute"))]
            let drew_gpu_stock = false;

            let showing_sim_stock = if drew_gpu_stock {
                true
            } else if let Some((vbuf, ibuf, icount)) = self.uploaded_sim_stock.active() {
                pass.set_pipeline(&self.sim_stock_pipeline);
                pass.set_vertex_buffer(0, vbuf.slice(..));
                pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..icount, 0, 0..1);
                true
            } else {
                false
            };

            // 2B. Shaded B-Rep solid (opaque normally, or translucent ghost when comparing against machined stock)
            if (!showing_sim_stock || highlight.ghost_part)
                && let Some(cad_gpu) = &self.uploaded_cad
                && cad_gpu.index_count > 0
            {
                if highlight.ghost_part {
                    pass.set_pipeline(&self.solid_ghost_pipeline);
                } else {
                    pass.set_pipeline(&self.solid_pipeline);
                }
                pass.set_vertex_buffer(0, cad_gpu.vertex_buf.slice(..));
                pass.set_index_buffer(cad_gpu.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..cad_gpu.index_count, 0, 0..1);
            }

            // Pass #6B: Animated 3D Revolved Cutter + Shank + Collet/Holder Assembly
            if let Some((vbuf, ibuf, icount)) = self.uploaded_sim_tool.active() {
                pass.set_pipeline(&self.sim_tool_pipeline);
                pass.set_vertex_buffer(0, vbuf.slice(..));
                pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..icount, 0, 0..1);
            }

            // 3. Translucent Stock & Z-Height Planes
            if let Some((ov_buf, vert_count)) = self.overlay_buf.active() {
                pass.set_pipeline(&self.overlay_pipeline);
                pass.set_vertex_buffer(0, ov_buf.slice(..));
                pass.draw(0..vert_count, 0..1);
            }

            // 3B. Translucent Shaded 3D Workholding Fixtures (Vise, Clamps, Spoilboard, Keep-Outs)
            if highlight.show_fixtures
                && let Some((vbuf, ibuf, icount)) = self.uploaded_fixtures.active()
            {
                pass.set_pipeline(&self.fixture_pipeline);
                pass.set_vertex_buffer(0, vbuf.slice(..));
                pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..icount, 0, 0..1);
            }

            // 4. Topological edges, Stock wireframe, WCS triad, 3D chain arrows, & Tab bridges
            if let Some((edge_buf, count)) = self.edge_buf.active() {
                pass.set_pipeline(&self.edge_pipeline);
                pass.set_vertex_buffer(0, edge_buf.slice(..));
                pass.draw(0..6, 0..count);
            }

            // 5. GPU-Instanced Toolpath Pass (500,000+ segments @ 60 FPS)
            if let Some(tp_gpu) = &self.uploaded_toolpaths
                && let Some((tp_buf, tp_count)) = &tp_gpu.buf
                && *tp_count > 0
            {
                pass.set_pipeline(&self.edge_pipeline);
                pass.set_vertex_buffer(0, tp_buf.slice(..));
                pass.draw(0..6, 0..*tp_count);
            }

            // 5B. Always-on-top 3D Part Transform Gizmo (depth_compare::Always so handles render
            // cleanly through solid parts when the pivot lies inside a model)
            if let Some((gov_buf, vert_count)) = self.gizmo_overlay_buf.active() {
                pass.set_pipeline(&self.gizmo_overlay_pipeline);
                pass.set_vertex_buffer(0, gov_buf.slice(..));
                pass.draw(0..vert_count, 0..1);
            }
            if let Some((gedge_buf, count)) = self.gizmo_edge_buf.active() {
                pass.set_pipeline(&self.gizmo_edge_pipeline);
                pass.set_vertex_buffer(0, gedge_buf.slice(..));
                pass.draw(0..6, 0..count);
            }
        }

        queue.submit(std::iter::once(encoder.finish()));
    }
}

fn hash_dvec3(h: &mut impl std::hash::Hasher, v: DVec3) {
    v.x.to_bits().hash(h);
    v.y.to_bits().hash(h);
    v.z.to_bits().hash(h);
}

fn hash_rigid_frame(h: &mut impl std::hash::Hasher, f: &RigidFrame3) {
    hash_dvec3(h, f.origin_mm);
    hash_dvec3(h, f.x_axis);
    hash_dvec3(h, f.y_axis);
    hash_dvec3(h, f.z_axis);
}

fn hash_pick_target(h: &mut impl std::hash::Hasher, target: &Option<PickTarget>) {
    match target {
        None => 0_u8.hash(h),
        Some(PickTarget::Face(fid)) => {
            1_u8.hash(h);
            fid.0.hash(h);
        }
        Some(PickTarget::Edge(eid)) => {
            2_u8.hash(h);
            eid.0.hash(h);
        }
        Some(PickTarget::Loop {
            loop_id,
            seed_edge,
            edges,
        }) => {
            3_u8.hash(h);
            loop_id.0.hash(h);
            seed_edge.0.hash(h);
            edges.len().hash(h);
            for e in edges {
                e.0.hash(h);
            }
        }
    }
}

fn hash_sketch_pick_hit(h: &mut impl std::hash::Hasher, hit: &Option<SketchPickHit>) {
    match hit {
        None => 0_u8.hash(h),
        Some(SketchPickHit::Entity {
            sketch_id,
            entity_id,
            ..
        }) => {
            1_u8.hash(h);
            sketch_id.hash(h);
            entity_id.hash(h);
        }
        Some(SketchPickHit::Region {
            sketch_id,
            region_id,
            ..
        }) => {
            2_u8.hash(h);
            sketch_id.hash(h);
            region_id.hash(h);
        }
    }
}

fn hash_unordered_u32_set<I: IntoIterator<Item = u32>>(h: &mut impl std::hash::Hasher, iter: I) {
    let mut count = 0_u64;
    let mut xor_acc = 0_u64;
    let mut sum_acc = 0_u64;
    for id in iter {
        let mut x = (id as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^= x >> 31;
        count += 1;
        xor_acc ^= x;
        sum_acc = sum_acc.wrapping_add(x);
    }
    count.hash(h);
    xor_acc.hash(h);
    sum_acc.hash(h);
}

fn hash_unordered_str_pair_set<'a, I: IntoIterator<Item = &'a (String, String)>>(
    h: &mut impl std::hash::Hasher,
    iter: I,
) {
    let mut count = 0_u64;
    let mut xor_acc = 0_u64;
    let mut sum_acc = 0_u64;
    for (a, b) in iter {
        let mut item_h = std::collections::hash_map::DefaultHasher::new();
        a.hash(&mut item_h);
        b.hash(&mut item_h);
        let x = item_h.finish();
        count += 1;
        xor_acc ^= x;
        sum_acc = sum_acc.wrapping_add(x);
    }
    count.hash(h);
    xor_acc.hash(h);
    sum_acc.hash(h);
}

fn compute_face_states_signature(doc_rev: Option<u64>, highlight: &HighlightState) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    doc_rev.hash(&mut h);
    match &highlight.hovered {
        Some(PickTarget::Face(fid)) => {
            1_u8.hash(&mut h);
            fid.0.hash(&mut h);
        }
        _ => 0_u8.hash(&mut h),
    }
    match &highlight.selected {
        Some(PickTarget::Face(fid)) => {
            1_u8.hash(&mut h);
            fid.0.hash(&mut h);
        }
        _ => 0_u8.hash(&mut h),
    }
    hash_unordered_u32_set(
        &mut h,
        highlight.extra_selected_faces.iter().map(|fid| fid.0),
    );
    h.finish()
}

fn compute_scene_edges_signature(
    doc_rev: Option<u64>,
    highlight: &HighlightState,
    camera: &CadCamera,
    fix_sig: u64,
) -> Option<u64> {
    // Live sketch rubber-banding/snap markers (depend on camera.basis) and interactive Measure tool
    // overlays always rebuild directly.
    if !highlight.sketch_preview_polys.is_empty()
        || highlight.sketch_snap_marker.is_some()
        || highlight.measure_state.is_some()
        || highlight.part_gizmo_preview_box.is_some()
    {
        return None;
    }

    let mut h = std::collections::hash_map::DefaultHasher::new();
    doc_rev.hash(&mut h);
    highlight.theme.is_light().hash(&mut h);
    highlight.is_sim_active().hash(&mut h);
    highlight.sim_stock_source.is_some().hash(&mut h);
    highlight.ghost_part.hash(&mut h);
    highlight.has_active_cad_world_transform().hash(&mut h);
    highlight.has_active_cad_rotary_transform().hash(&mut h);
    hash_rigid_frame(&mut h, &highlight.cad_model_pose);
    highlight.sim_rotary_deg.to_bits().hash(&mut h);
    camera.scene_radius_mm.to_bits().hash(&mut h);

    hash_pick_target(&mut h, &highlight.hovered);
    hash_pick_target(&mut h, &highlight.selected);
    hash_unordered_u32_set(
        &mut h,
        highlight.extra_selected_edges.iter().map(|eid| eid.0),
    );

    hash_sketch_pick_hit(&mut h, &highlight.hovered_sketch);
    hash_sketch_pick_hit(&mut h, &highlight.selected_sketch);
    hash_unordered_str_pair_set(&mut h, &highlight.extra_selected_sketch_regions);
    hash_unordered_str_pair_set(&mut h, &highlight.extra_selected_sketch_entities);

    highlight.sketch_visuals.len().hash(&mut h);
    for vis in &highlight.sketch_visuals {
        vis.revision.hash(&mut h);
        (std::sync::Arc::as_ptr(&vis.sketch) as usize).hash(&mut h);
        vis.sketch.visible.hash(&mut h);
        hash_rigid_frame(&mut h, &vis.world_frame);
    }

    highlight.show_stock.hash(&mut h);
    match &highlight.stock {
        None => 0_u8.hash(&mut h),
        Some(ResolvedStockGeometry::Box {
            aabb_wcs,
            local_half_extents_mm,
            frame_wcs,
        }) => {
            1_u8.hash(&mut h);
            hash_dvec3(&mut h, aabb_wcs.min);
            hash_dvec3(&mut h, aabb_wcs.max);
            hash_dvec3(&mut h, *local_half_extents_mm);
            hash_rigid_frame(&mut h, frame_wcs);
        }
        Some(ResolvedStockGeometry::Cylinder {
            axis,
            center_wcs,
            axis_dir_wcs,
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        }) => {
            2_u8.hash(&mut h);
            match axis {
                chip_cam::StockAxis::X => 0_u8,
                chip_cam::StockAxis::Y => 1_u8,
                chip_cam::StockAxis::Z => 2_u8,
            }
            .hash(&mut h);
            hash_dvec3(&mut h, *center_wcs);
            hash_dvec3(&mut h, *axis_dir_wcs);
            radius_mm.to_bits().hash(&mut h);
            min_axial_mm.to_bits().hash(&mut h);
            max_axial_mm.to_bits().hash(&mut h);
        }
    }

    match &highlight.rotary {
        None => 0_u8.hash(&mut h),
        Some(rot) => {
            1_u8.hash(&mut h);
            rot.axis.hash(&mut h);
            rot.direction.hash(&mut h);
            hash_dvec3(&mut h, rot.center_wcs);
            rot.stock_u_min.to_bits().hash(&mut h);
            rot.stock_u_max.to_bits().hash(&mut h);
            rot.stock_outer_radius_mm.to_bits().hash(&mut h);
            rot.clearance_radius_mm.to_bits().hash(&mut h);
            rot.chuck_end_positive.hash(&mut h);
            rot.chuck_u_min.to_bits().hash(&mut h);
            rot.chuck_u_max.to_bits().hash(&mut h);
            rot.chuck_radius_mm.to_bits().hash(&mut h);
        }
    }

    highlight.show_fixtures.hash(&mut h);
    fix_sig.hash(&mut h);
    match &highlight.probed_pin_datum {
        None => 0_u8.hash(&mut h),
        Some(pd) => {
            1_u8.hash(&mut h);
            pd.summary.fixture_id.hash(&mut h);
            pd.summary.pin_id.hash(&mut h);
            pd.summary.grid_coord.hash(&mut h);
            pd.summary.wcs_anchored_to_pin.hash(&mut h);
            pd.summary.pin_diameter_mm.to_bits().hash(&mut h);
            pd.summary.pin_xy_wcs_mm[0].to_bits().hash(&mut h);
            pd.summary.pin_xy_wcs_mm[1].to_bits().hash(&mut h);
            pd.plate_top_z_wcs.to_bits().hash(&mut h);
            pd.pin_top_z_wcs.to_bits().hash(&mut h);
            pd.summary.secondary_pins.len().hash(&mut h);
            for sec in &pd.summary.secondary_pins {
                sec.pin_id.hash(&mut h);
                sec.pin_xy_wcs_mm[0].to_bits().hash(&mut h);
                sec.pin_xy_wcs_mm[1].to_bits().hash(&mut h);
            }
        }
    }
    hash_rigid_frame(&mut h, &highlight.wcs_frame);

    highlight.z_planes_wcs.len().hash(&mut h);
    for zp in &highlight.z_planes_wcs {
        zp.z_wcs.to_bits().hash(&mut h);
        for c in zp.fill_rgba {
            c.to_bits().hash(&mut h);
        }
        for c in zp.border_rgba {
            c.to_bits().hash(&mut h);
        }
    }

    match &highlight.boundary_preview {
        None => 0_u8.hash(&mut h),
        Some(bp) => {
            (std::sync::Arc::as_ptr(bp) as usize).hash(&mut h);
            match bp.as_ref() {
                BoundaryPreviewOverlay::Planar2D {
                    top_z_wcs,
                    bottom_z_wcs,
                    show_effective,
                    nominal_region,
                    effective_region,
                    avoid_nominal_region,
                    avoid_effective_region,
                    ..
                } => {
                    1_u8.hash(&mut h);
                    top_z_wcs.to_bits().hash(&mut h);
                    bottom_z_wcs.to_bits().hash(&mut h);
                    show_effective.hash(&mut h);
                    nominal_region.regions.len().hash(&mut h);
                    effective_region.regions.len().hash(&mut h);
                    avoid_nominal_region.regions.len().hash(&mut h);
                    avoid_effective_region.regions.len().hash(&mut h);
                }
                BoundaryPreviewOverlay::StockOuterEnvelope {
                    top_z_wcs,
                    bottom_z_wcs,
                    stock_region,
                    avoid_nominal_region,
                    avoid_effective_region,
                    ..
                } => {
                    2_u8.hash(&mut h);
                    top_z_wcs.to_bits().hash(&mut h);
                    bottom_z_wcs.to_bits().hash(&mut h);
                    stock_region.regions.len().hash(&mut h);
                    avoid_nominal_region.regions.len().hash(&mut h);
                    avoid_effective_region.regions.len().hash(&mut h);
                }
                BoundaryPreviewOverlay::RotarySector {
                    window,
                    avoid_axial_bands,
                    ..
                } => {
                    3_u8.hash(&mut h);
                    window.u_start.to_bits().hash(&mut h);
                    window.u_end.to_bits().hash(&mut h);
                    window.start_angle_deg.to_bits().hash(&mut h);
                    window.end_angle_deg.to_bits().hash(&mut h);
                    window.r_floor.to_bits().hash(&mut h);
                    window.r_ceiling.to_bits().hash(&mut h);
                    avoid_axial_bands.len().hash(&mut h);
                }
            }
        }
    }

    highlight.chain_arrows.len().hash(&mut h);
    for arr in &highlight.chain_arrows {
        hash_dvec3(&mut h, arr.anchor_world_mm);
        hash_dvec3(&mut h, arr.tangent_world);
        hash_dvec3(&mut h, arr.side_normal_world);
    }

    highlight.show_toolpaths.hash(&mut h);
    if highlight.show_toolpaths {
        highlight.toolpaths.len().hash(&mut h);
        for entry in &highlight.toolpaths {
            entry.is_focused.hash(&mut h);
            entry.cache_key.hash(&mut h);
            entry.toolpath.tab_markers_wcs.len().hash(&mut h);
            entry
                .toolpath
                .tab_markers_wcs
                .iter()
                .filter(|t| t.is_shared_bridge)
                .count()
                .hash(&mut h);
        }
    }

    match &highlight.preview_tab_marker_wcs {
        None => 0_u8.hash(&mut h),
        Some(tab) => {
            1_u8.hash(&mut h);
            hash_dvec3(&mut h, tab.center_wcs);
            tab.tangent_xy.x.to_bits().hash(&mut h);
            tab.tangent_xy.y.to_bits().hash(&mut h);
            tab.width_mm.to_bits().hash(&mut h);
            tab.height_mm.to_bits().hash(&mut h);
            tab.is_triangular.hash(&mut h);
            tab.is_shared_bridge.hash(&mut h);
        }
    }

    highlight.show_reach_heatmap.hash(&mut h);
    if highlight.show_reach_heatmap
        && let Some(r) = &highlight.reach_analysis
    {
        (std::sync::Arc::as_ptr(r) as usize).hash(&mut h);
        r.highlight_faces.len().hash(&mut h);
        r.highlight_edges.len().hash(&mut h);
    }

    Some(h.finish())
}

fn create_vp_bind_group(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    uniform_buf: &wgpu::Buffer,
    face_state_buf: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("chip_vp_bg"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: face_state_buf.as_entire_binding(),
            },
        ],
    })
}

/// Process-wide serialization lock for [`ViewportRenderer::new`] shader & render-pipeline
/// compilation. On Windows DX12 with FXC (`d3dcompiler_47.dll`), `wgpu-hal`'s shader cache shares
/// `ID3DBlob` objects whose COM `AddRef`/`Release` is non-atomic; serializing pipeline builds
/// prevents concurrent thread races inside FXC during offscreen rendering.
fn with_viewport_pipeline_compile_lock<R>(f: impl FnOnce() -> R) -> R {
    static PIPELINE_COMPILE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = PIPELINE_COMPILE_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    f()
}

/// Renders a scene headless on an existing shared `(wgpu::Device, wgpu::Queue)` (so zero-readback
/// [`SimStockRenderSource::GpuGrid`] handles from [`chip_sim::GpuSimContext`] can be rendered on
/// the exact same device) and returns tightly-packed RGBA8 pixel bytes (`width * height * 4`).
pub fn render_offscreen_rgba_on_device(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    doc: Option<&CadDocument>,
    camera: &CadCamera,
    highlight: &HighlightState,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let mut vp = with_viewport_pipeline_compile_lock(|| ViewportRenderer::new(device));
    vp.targets = Some(FrameTargets::create(device, width, height));
    vp.render_internal(
        device,
        queue,
        camera,
        doc.map(|d| (d, 1)),
        highlight,
        DisplayUnit::Millimeter,
    );

    let Some(targets) = &vp.targets else {
        return Err("missing offscreen frame targets".to_string());
    };
    let w = targets.width;
    let h = targets.height;
    let unpadded_row = w * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_row = unpadded_row.div_ceil(align) * align;

    let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("chip_offscreen_readback"),
        size: (padded_row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("chip_readback_encoder"),
    });
    encoder.copy_texture_to_buffer(
        targets._resolved_color.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback_buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::once(encoder.finish()));

    let slice = readback_buf.slice(..);
    let (tx, rx) = crossbeam_channel::bounded(1);
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    rx.recv()
        .map_err(|e| format!("readback channel failed: {e}"))?
        .map_err(|e| format!("buffer map failed: {e}"))?;

    let mapped = slice
        .get_mapped_range()
        .map_err(|e| format!("get_mapped_range failed: {e}"))?;
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h {
        let start = (row * padded_row) as usize;
        let end = start + (unpadded_row as usize);
        pixels.extend_from_slice(&mapped[start..end]);
    }
    drop(mapped);
    readback_buf.unmap();
    Ok(pixels)
}

/// Encodes tightly-packed RGBA8 pixel bytes into a PNG byte buffer.
pub fn encode_rgba_to_png(pixels: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut png_bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
    use image::ImageEncoder as _;
    encoder
        .write_image(pixels, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(png_bytes)
}

/// Renders an optional [`CadDocument`] completely headless via `wgpu` (e.g. Mesa Lavapipe in CI
/// or headless MCP viewport capture) and returns tightly-packed RGBA8 pixel bytes.
pub fn render_offscreen_rgba_headless(
    doc: Option<&CadDocument>,
    camera: &CadCamera,
    highlight: &HighlightState,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::default(),
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .map_err(|e| format!("failed to request wgpu adapter: {e}"))?;

    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .map_err(|e| format!("failed to create wgpu device: {e}"))?;

    render_offscreen_rgba_on_device(&device, &queue, doc, camera, highlight, width, height)
}

/// Renders a [`CadDocument`] completely headless via `wgpu` (e.g. Mesa Lavapipe in CI)
/// and encodes an RGBA8 PNG byte buffer.
#[cfg(test)]
pub fn render_offscreen_png(
    doc: &CadDocument,
    camera: &CadCamera,
    highlight: &HighlightState,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let pixels = render_offscreen_rgba_headless(Some(doc), camera, highlight, width, height)?;
    encode_rgba_to_png(&pixels, width, height)
}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tab_cache_tests {
    use super::*;
    use chip_cad::{CadKernel as _, MonstertruckKernel};
    use chip_fixtures::sample_machined_plate_step;
    use chip_math::DEFAULT_TESS_CHORD_TOL_MM;

    #[test]
    fn invalidate_scene_caches_clears_all_uploaded_tab_state() {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::default(),
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("wgpu adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("wgpu device");

        let step = sample_machined_plate_step().expect("sample plate step");
        let doc = MonstertruckKernel
            .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .expect("load plate");
        let mut cam = CadCamera::default();
        cam.fit_aabb(&doc.aabb_mm);
        let hl = HighlightState::default();

        let mut vp = ViewportRenderer::new(&device);
        vp.targets = Some(FrameTargets::create(&device, 128, 128));
        assert!(!vp.has_cached_scene_state());

        vp.render_internal(
            &device,
            &queue,
            &cam,
            Some((&doc, 1)),
            &hl,
            DisplayUnit::Millimeter,
        );
        assert!(
            vp.has_cached_scene_state(),
            "rendering a CAD document must populate GPU scene caches"
        );

        vp.invalidate_scene_caches();
        assert!(
            !vp.has_cached_scene_state(),
            "invalidate_scene_caches must clear every cached per-tab GPU key"
        );
    }
}
