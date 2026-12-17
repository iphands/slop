//! The renderer: shadow pass → MSAA HDR lit pass → resolve → ACES tonemap into the surface.
//!
//! Everything sized by the scene is created once; everything sized by the window is recreated on
//! resize. Per frame: two `write_buffer`s (camera UBO, instance storage — pre-sized, reused CPU
//! staging) and one command encoder.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use glass_window::offaxis::{self, Screen};
use glass_window::scene::{MESH_COUNT, Material, MeshId, ROOM_DEPTH, Scene, build_meshes};
use wgpu::util::DeviceExt as _;

pub const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const SHADOW_SIZE: u32 = 2048;
pub const NEAR: f32 = 0.01;
pub const FAR: f32 = 4.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CameraGpu {
    pub view_proj: [[f32; 4]; 4],
    pub light_view_proj: [[f32; 4]; 4],
    pub eye: [f32; 4],
    pub light_dir: [f32; 4],
    pub light_color: [f32; 4],
    pub room: [f32; 4],
    pub params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InstGpu {
    pub model: [[f32; 4]; 4],
    pub normal: [[f32; 4]; 4],
    pub color_rough: [f32; 4],
    pub emis_metal: [f32; 4],
    pub flags: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct TonemapGpu {
    pub exposure: f32,
    pub grid: f32,
    pub px_per_cm: [f32; 2],
}

/// Render options that change pipelines (fixed for a run; T7 compares them).
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub msaa: u32,
    pub shadows: bool,
    /// Overlay a 1 cm grid on the glass plane (`--debug-grid`, for the ruler check).
    pub debug_grid: bool,
}

#[derive(Debug)]
pub struct Mesh {
    pub vb: wgpu::Buffer,
    pub ib: wgpu::Buffer,
    pub count: u32,
}

/// Window-sized render targets: MSAA colour (if any), resolved HDR, depth, tonemap bind group.
#[derive(Debug)]
pub struct Targets {
    pub msaa_color: Option<wgpu::TextureView>,
    pub hdr: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    pub tonemap_bg: wgpu::BindGroup,
}

#[derive(Debug)]
pub struct Renderer {
    opts: Options,
    meshes: Vec<Mesh>,
    camera_buf: wgpu::Buffer,
    inst_buf: wgpu::Buffer,
    inst_cpu: Vec<InstGpu>,
    scene_bg: wgpu::BindGroup,
    shadow_bg: wgpu::BindGroup,
    shadow_view: wgpu::TextureView,
    shadow_pipe: wgpu::RenderPipeline,
    lit_pipe: wgpu::RenderPipeline,
    tonemap_pipe: wgpu::RenderPipeline,
    tonemap_bgl: wgpu::BindGroupLayout,
    tonemap_buf: wgpu::Buffer,
    targets: Targets,
    size_px: (u32, u32),
    light_view_proj: Mat4,
    light_dir: Vec3,
}

pub fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<glass_window::mesh::Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

/// Key light: from above, slightly front-right of the viewer, into the room. Orthographic
/// shadow frustum fitted to the room's bounding sphere.
fn key_light(screen: Screen) -> (Vec3, Mat4) {
    let dir = Vec3::new(-0.35, -1.0, -0.55).normalize();
    let centre = Vec3::new(0.0, 0.0, -ROOM_DEPTH * 0.5 + 0.04);
    let radius = 0.5 * Vec3::new(screen.w_m, screen.h_m, ROOM_DEPTH + 0.16).length() + 0.02;
    let view = glam::camera::rh::view::look_at_mat4(centre - dir * 2.0, centre, Vec3::Y);
    let proj = glam::camera::rh::proj::directx::orthographic(
        -radius,
        radius,
        -radius,
        radius,
        2.0 - radius,
        2.0 + radius,
    );
    (dir, proj * view)
}

/// One instance's GPU record. `wall_grid` draws the room's 5 cm grid on it (`lit.wgsl`).
pub fn inst_gpu(model: Mat4, m: &Material, wall_grid: bool) -> InstGpu {
    // Inverse-transpose of the model 3x3: correct normals under non-uniform scale.
    let n = Mat4::from_mat3(glam::Mat3::from_mat4(model).inverse().transpose());
    InstGpu {
        model: model.to_cols_array_2d(),
        normal: n.to_cols_array_2d(),
        color_rough: m.base_color.extend(m.roughness).to_array(),
        emis_metal: m.emissive.extend(m.metallic).to_array(),
        flags: [wall_grid as u32 as f32, 0.0, 0.0, 0.0],
    }
}

/// Upload one procedural mesh (shared by the room and world renderers).
pub fn upload_mesh(device: &wgpu::Device, m: &glass_window::mesh::MeshData) -> Mesh {
    Mesh {
        vb: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("vb"),
            contents: bytemuck::cast_slice(&m.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }),
        ib: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ib"),
            contents: bytemuck::cast_slice(&m.indices),
            usage: wgpu::BufferUsages::INDEX,
        }),
        count: m.indices.len() as u32,
    }
}

/// Group 0 of the lit/shadow/line shaders: camera UBO + instance storage (`common.wgsl`).
pub fn scene_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("scene"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: vf,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: vf,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Group 1 of the lit shader: shadow map + comparison sampler.
pub fn shadow_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("shadow"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
        ],
    })
}

/// The lit (PBR-lite) pipeline into the HDR target.
pub fn lit_pipeline(
    device: &wgpu::Device,
    scene_bgl: &wgpu::BindGroupLayout,
    shadow_bgl: &wgpu::BindGroupLayout,
    msaa: u32,
) -> wgpu::RenderPipeline {
    let common = include_str!("shaders/common.wgsl");
    let lit_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("lit.wgsl"),
        source: wgpu::ShaderSource::Wgsl(
            format!("{common}\n{}", include_str!("shaders/lit.wgsl")).into(),
        ),
    });
    let lit_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("lit"),
        bind_group_layouts: &[Some(scene_bgl), Some(shadow_bgl)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("lit"),
        layout: Some(&lit_layout),
        vertex: wgpu::VertexState {
            module: &lit_mod,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(vertex_layout())],
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: Some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &lit_mod,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(HDR.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// HDR → ACES → surface-format tonemap pass (bind group layout, params UBO, pipeline).
#[derive(Debug)]
pub struct Tonemap {
    pub bgl: wgpu::BindGroupLayout,
    pub buf: wgpu::Buffer,
    pub pipe: wgpu::RenderPipeline,
}

impl Tonemap {
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat) -> Self {
        let tonemap_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tonemap.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/tonemap.wgsl").into()),
        });
        let tonemap_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tonemap"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let tonemap_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("tonemap"),
            contents: bytemuck::bytes_of(&TonemapGpu {
                exposure: 1.0,
                grid: 0.0,
                px_per_cm: [1.0, 1.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let tonemap_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tonemap"),
            bind_group_layouts: &[Some(&tonemap_bgl)],
            immediate_size: 0,
        });
        let tonemap_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tonemap"),
            layout: Some(&tonemap_layout),
            vertex: wgpu::VertexState {
                module: &tonemap_mod,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &tonemap_mod,
                entry_point: Some("fs_tonemap"),
                compilation_options: Default::default(),
                targets: &[Some(surface_format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            bgl: tonemap_bgl,
            buf: tonemap_buf,
            pipe: tonemap_pipe,
        }
    }
}

impl Renderer {
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        scene: &Scene,
        opts: Options,
    ) -> Self {
        let meshes = build_meshes(scene.screen)
            .iter()
            .map(|m| upload_mesh(device, m))
            .collect::<Vec<_>>();
        debug_assert_eq!(meshes.len(), MESH_COUNT);

        let camera_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera"),
            size: std::mem::size_of::<CameraGpu>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let inst_cpu = vec![InstGpu::zeroed(); scene.instances.len()];
        let inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: (std::mem::size_of::<InstGpu>() * inst_cpu.len().max(1)) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let scene_bgl = scene_bgl(device);
        let scene_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &scene_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: inst_buf.as_entire_binding(),
                },
            ],
        });

        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow map"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let shadow_view = shadow_tex.create_view(&Default::default());
        let shadow_samp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow cmp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_bgl = shadow_bgl(device);
        let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow"),
            layout: &shadow_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&shadow_samp),
                },
            ],
        });

        let common = include_str!("shaders/common.wgsl");
        let shadow_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow.wgsl"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{common}\n{}", include_str!("shaders/shadow.wgsl")).into(),
            ),
        });

        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow"),
            bind_group_layouts: &[Some(&scene_bgl)],
            immediate_size: 0,
        });
        let shadow_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_mod,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[Some(vertex_layout())],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Front), // back faces into the map: less acne
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });

        let lit_pipe = lit_pipeline(device, &scene_bgl, &shadow_bgl, opts.msaa);

        let Tonemap {
            bgl: tonemap_bgl,
            buf: tonemap_buf,
            pipe: tonemap_pipe,
        } = Tonemap::new(device, surface_format);

        let targets =
            Self::make_targets(device, &tonemap_bgl, &tonemap_buf, width, height, opts.msaa);
        let (light_dir, light_view_proj) = key_light(scene.screen);
        Self {
            opts,
            meshes,
            camera_buf,
            inst_buf,
            inst_cpu,
            scene_bg,
            shadow_bg,
            shadow_view,
            shadow_pipe,
            lit_pipe,
            tonemap_pipe,
            tonemap_bgl,
            tonemap_buf,
            targets,
            size_px: (width.max(1), height.max(1)),
            light_view_proj,
            light_dir,
        }
    }

    pub fn make_targets(
        device: &wgpu::Device,
        tonemap_bgl: &wgpu::BindGroupLayout,
        tonemap_buf: &wgpu::Buffer,
        width: u32,
        height: u32,
        msaa: u32,
    ) -> Targets {
        let size = wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        };
        let tex = |label, format, samples, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let hdr = tex(
            "hdr",
            HDR,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let msaa_color = (msaa > 1).then(|| {
            tex(
                "hdr msaa",
                HDR,
                msaa,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            )
        });
        let depth = tex("depth", DEPTH, msaa, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let tonemap_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tonemap"),
            layout: tonemap_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&hdr),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: tonemap_buf.as_entire_binding(),
                },
            ],
        });
        Targets {
            msaa_color,
            hdr,
            depth,
            tonemap_bg,
        }
    }

    /// Pixel size of the render targets (the view's rect).
    pub fn size(&self) -> (u32, u32) {
        self.size_px
    }

    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.targets = Self::make_targets(
            device,
            &self.tonemap_bgl,
            &self.tonemap_buf,
            width,
            height,
            self.opts.msaa,
        );
        self.size_px = (width.max(1), height.max(1));
    }

    /// Upload this frame's camera + instances and record all passes into `enc`, ending in
    /// `surface_view`.
    pub fn render(
        &mut self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        surface_view: &wgpu::TextureView,
        scene: &Scene,
        eye: Vec3,
        time: f32,
    ) {
        let (proj, view) = offaxis::off_axis(scene.screen, eye, NEAR, FAR);
        let cam = CameraGpu {
            view_proj: (proj * view).to_cols_array_2d(),
            light_view_proj: self.light_view_proj.to_cols_array_2d(),
            eye: eye.extend(1.0).to_array(),
            light_dir: self.light_dir.extend(0.0).to_array(),
            light_color: [3.2, 3.0, 2.7, 0.0],
            room: [scene.screen.w_m, scene.screen.h_m, ROOM_DEPTH, time],
            params: [
                0.35,
                self.opts.shadows as u32 as f32,
                1.0 / SHADOW_SIZE as f32,
                1.0,
            ],
        };
        queue.write_buffer(&self.camera_buf, 0, bytemuck::bytes_of(&cam));
        for (dst, i) in self.inst_cpu.iter_mut().zip(&scene.instances) {
            *dst = inst_gpu(i.model, &i.material, i.mesh == MeshId::Room);
        }
        queue.write_buffer(&self.inst_buf, 0, bytemuck::cast_slice(&self.inst_cpu));
        let tm = TonemapGpu {
            exposure: 1.0,
            grid: self.opts.debug_grid as u32 as f32,
            px_per_cm: [
                self.size_px.0 as f32 / (scene.screen.w_m * 100.0),
                self.size_px.1 as f32 / (scene.screen.h_m * 100.0),
            ],
        };
        queue.write_buffer(&self.tonemap_buf, 0, bytemuck::bytes_of(&tm));

        if self.opts.shadows {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.shadow_pipe);
            pass.set_bind_group(0, &self.scene_bg, &[]);
            // The room only receives shadows (its ceiling would otherwise shade everything).
            self.draw_instances(&mut pass, scene, |i| i != MeshId::Room);
        }

        {
            let (view, resolve) = match &self.targets.msaa_color {
                Some(m) => (m, Some(&self.targets.hdr)),
                None => (&self.targets.hdr, None),
            };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("lit"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: resolve,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.10,
                            g: 0.13,
                            b: 0.19,
                            a: 1.0,
                        }),
                        store: if resolve.is_some() {
                            wgpu::StoreOp::Discard
                        } else {
                            wgpu::StoreOp::Store
                        },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.targets.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.lit_pipe);
            pass.set_bind_group(0, &self.scene_bg, &[]);
            pass.set_bind_group(1, &self.shadow_bg, &[]);
            self.draw_instances(&mut pass, scene, |_| true);
        }

        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tonemap"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: surface_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.tonemap_pipe);
        pass.set_bind_group(0, &self.targets.tonemap_bg, &[]);
        pass.draw(0..3, 0..1);
    }

    fn draw_instances(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        scene: &Scene,
        keep: impl Fn(MeshId) -> bool,
    ) {
        for (idx, inst) in scene.instances.iter().enumerate() {
            if !keep(inst.mesh) {
                continue;
            }
            let m = &self.meshes[inst.mesh as usize];
            pass.set_vertex_buffer(0, m.vb.slice(..));
            pass.set_index_buffer(m.ib.slice(..), wgpu::IndexFormat::Uint32);
            let i = idx as u32;
            pass.draw_indexed(0..m.count, 0, i..i + 1);
        }
    }
}
