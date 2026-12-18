//! The world (third-person debug) view renderer: the lit dummy user + laptop + desk, the
//! frustum / screen outline / webcam cone lines, and the live real view on the laptop's screen.
//! Shares the room renderer's lit shader, tonemap and target code (`render.rs`); its own camera
//! is the fixed [`Observer`]. Everything sized by the frame is created once: per frame it does
//! three `write_buffer`s and records into the caller's encoder.

use bytemuck::Zeroable as _;
use glam::{Mat4, Vec3};
use glass_window::config::CameraGeom;
use glass_window::offaxis::Screen;
use glass_window::scene::ROOM_DEPTH;
use glass_window::world::{
    self, DummyPose, LINE_VERTS, LineVertex, Observer, PART_COUNT, WORLD_MESH_COUNT, WorldFrame,
    WorldMesh, line_verts,
};

use crate::render::{
    self, CameraGpu, DEPTH, HDR, InstGpu, Mesh, Renderer, Targets, Tonemap, vertex_layout,
};

/// Index of the laptop screen quad in the instance buffer (after the lit parts).
const SCREEN_INST: u32 = PART_COUNT as u32;

#[derive(Debug)]
pub struct WorldRenderer {
    msaa: u32,
    meshes: Vec<Mesh>,
    camera_buf: wgpu::Buffer,
    inst_buf: wgpu::Buffer,
    inst_cpu: Vec<InstGpu>,
    line_buf: wgpu::Buffer,
    scene_bg: wgpu::BindGroup,
    /// 1x1 shadow map: the lit shader binds one, the world view runs with shadows off.
    shadow_bg: wgpu::BindGroup,
    lit_pipe: wgpu::RenderPipeline,
    line_pipe: wgpu::RenderPipeline,
    xray_pipe: wgpu::RenderPipeline,
    screen_pipe: wgpu::RenderPipeline,
    tonemap: Tonemap,
    targets: Targets,
    size_px: (u32, u32),
    frame: WorldFrame,
    /// Draw the webcam's cyan FOV cone (`--webcam-cone`, key `C`). Off by default.
    pub show_cone: bool,
}

impl WorldRenderer {
    /// `view_bgl` = the compose pass's texture + sampler layout: the real view's
    /// [`crate::compose::ViewTarget::bind`] is bound as group 1 of the screen pipeline.
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        size: (u32, u32),
        msaa: u32,
        view_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let meshes = world::build_world_meshes()
            .iter()
            .map(|m| render::upload_mesh(device, m))
            .collect::<Vec<_>>();
        debug_assert_eq!(meshes.len(), WORLD_MESH_COUNT);
        let camera_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world camera"),
            size: std::mem::size_of::<CameraGpu>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let inst_cpu = vec![InstGpu::zeroed(); PART_COUNT + 1];
        let inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world instances"),
            size: (std::mem::size_of::<InstGpu>() * inst_cpu.len()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let line_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world lines"),
            size: (std::mem::size_of::<LineVertex>() * LINE_VERTS) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let scene_bgl = render::scene_bgl(device);
        let scene_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world scene"),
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
        let shadow_bgl = render::shadow_bgl(device);
        let shadow_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("world shadow (unused)"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default());
        let shadow_samp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("world shadow cmp"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world shadow"),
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
        let lit_pipe = render::lit_pipeline(device, &scene_bgl, &shadow_bgl, msaa);

        let common = include_str!("shaders/common.wgsl");
        let module = |label: &'static str, src: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(format!("{common}\n{src}").into()),
            })
        };
        let lines_mod = module("lines.wgsl", include_str!("shaders/lines.wgsl"));
        let screen_mod = module("screen_tex.wgsl", include_str!("shaders/screen_tex.wgsl"));
        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("world lines"),
            bind_group_layouts: &[Some(&scene_bgl)],
            immediate_size: 0,
        });
        let line = |label, fs, compare| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&line_layout),
                vertex: wgpu::VertexState {
                    module: &lines_mod,
                    entry_point: Some("vs_line"),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_layout())], // LineVertex = pos + colour, 2 × f32x3
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::LineList,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: msaa,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &lines_mod,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(HDR.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let xray_pipe = line(
            "world lines x-ray",
            "fs_xray",
            wgpu::CompareFunction::Always,
        );
        let line_pipe = line("world lines", "fs_line", wgpu::CompareFunction::LessEqual);
        let screen_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("world screen"),
            bind_group_layouts: &[Some(&scene_bgl), Some(view_bgl)],
            immediate_size: 0,
        });
        let screen_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("world screen"),
            layout: Some(&screen_layout),
            vertex: wgpu::VertexState {
                module: &screen_mod,
                entry_point: Some("vs_screen"),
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
                module: &screen_mod,
                entry_point: Some("fs_screen"),
                compilation_options: Default::default(),
                targets: &[Some(HDR.into())],
            }),
            multiview_mask: None,
            cache: None,
        });

        let tonemap = Tonemap::new(device, surface_format);
        let size_px = (size.0.max(1), size.1.max(1));
        let targets = Renderer::make_targets(
            device,
            &tonemap.bgl,
            &tonemap.buf,
            size_px.0,
            size_px.1,
            msaa,
        );
        Self {
            msaa,
            meshes,
            camera_buf,
            inst_buf,
            inst_cpu,
            line_buf,
            scene_bg,
            shadow_bg,
            lit_pipe,
            line_pipe,
            xray_pipe,
            screen_pipe,
            tonemap,
            targets,
            size_px,
            frame: WorldFrame::new(),
            show_cone: false,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size_px
    }

    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.size_px = (width.max(1), height.max(1));
        self.targets = Renderer::make_targets(
            device,
            &self.tonemap.bgl,
            &self.tonemap.buf,
            self.size_px.0,
            self.size_px.1,
            self.msaa,
        );
    }

    /// Record the world view into `out` (a view target). `real_view` samples the real view's
    /// target, rendered earlier in the same encoder.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        out: &wgpu::TextureView,
        real_view: &wgpu::BindGroup,
        screen: Screen,
        cam: CameraGeom,
        pose: &DummyPose,
        render_eye: Vec3,
    ) {
        world::build_world(&mut self.frame, screen, cam, pose, render_eye);
        let obs = Observer::for_screen(screen);
        let aspect = self.size_px.0 as f32 / self.size_px.1 as f32;
        // Key light from above, behind-left of the user (the observer's side), into the scene.
        let light_dir = Vec3::new(0.4, -1.0, -0.6).normalize();
        let gpu_cam = CameraGpu {
            view_proj: (obs.proj(aspect) * obs.view()).to_cols_array_2d(),
            light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            eye: obs.eye.extend(1.0).to_array(),
            light_dir: light_dir.extend(0.0).to_array(),
            light_color: [3.0, 2.9, 2.7, 0.0],
            room: [screen.w_m, screen.h_m, ROOM_DEPTH, 0.0],
            // No fog (it is tuned to the room's depth), shadows off.
            params: [0.0, 0.0, 1.0, 1.0],
        };
        queue.write_buffer(&self.camera_buf, 0, bytemuck::bytes_of(&gpu_cam));
        for (dst, i) in self.inst_cpu.iter_mut().zip(&self.frame.instances) {
            *dst = render::inst_gpu(i.model, &i.material, false);
        }
        self.inst_cpu[SCREEN_INST as usize] = render::inst_gpu(
            self.frame.screen_model,
            &glass_window::scene::Material {
                base_color: Vec3::ZERO,
                roughness: 1.0,
                metallic: 0.0,
                emissive: Vec3::ZERO,
            },
            false,
        );
        queue.write_buffer(&self.inst_buf, 0, bytemuck::cast_slice(&self.inst_cpu));
        queue.write_buffer(&self.line_buf, 0, bytemuck::cast_slice(&self.frame.lines));

        {
            let (view, resolve) = match &self.targets.msaa_color {
                Some(m) => (m, Some(&self.targets.hdr)),
                None => (&self.targets.hdr, None),
            };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("world"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: resolve,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.05,
                            g: 0.06,
                            b: 0.08,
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
            pass.set_bind_group(0, &self.scene_bg, &[]);
            // Lit parts.
            pass.set_pipeline(&self.lit_pipe);
            pass.set_bind_group(1, &self.shadow_bg, &[]);
            for (idx, inst) in self.frame.instances.iter().enumerate() {
                let m = &self.meshes[inst.mesh as usize];
                pass.set_vertex_buffer(0, m.vb.slice(..));
                pass.set_index_buffer(m.ib.slice(..), wgpu::IndexFormat::Uint32);
                let i = idx as u32;
                pass.draw_indexed(0..m.count, 0, i..i + 1);
            }
            // The laptop screen, showing the real view.
            pass.set_pipeline(&self.screen_pipe);
            pass.set_bind_group(1, real_view, &[]);
            let q = &self.meshes[WorldMesh::Quad as usize];
            pass.set_vertex_buffer(0, q.vb.slice(..));
            pass.set_index_buffer(q.ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..q.count, 0, SCREEN_INST..SCREEN_INST + 1);
            // Lines: dim through everything, then bright where visible.
            pass.set_vertex_buffer(0, self.line_buf.slice(..));
            let n = line_verts(self.show_cone) as u32;
            pass.set_pipeline(&self.xray_pipe);
            pass.draw(0..n, 0..1);
            pass.set_pipeline(&self.line_pipe);
            pass.draw(0..n, 0..1);
        }

        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("world tonemap"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out,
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
        pass.set_pipeline(&self.tonemap.pipe);
        pass.set_bind_group(0, &self.targets.tonemap_bg, &[]);
        pass.draw(0..3, 0..1);
    }
}
