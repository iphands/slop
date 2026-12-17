//! Offscreen view targets and the compose pass that puts them on the surface (main view full,
//! PiP inset top-right with a border). Each view renders at the pixel size of the rect it
//! occupies, so the blit is 1:1 — the inset is a properly antialiased scaled copy, not a
//! minified full-size frame.

use glass_window::view::Rect;

/// A colour texture a view renders into and the compose pass samples. Surface format, so
/// `Renderer`'s tonemap pipeline can target it unchanged.
#[derive(Debug)]
pub struct ViewTarget {
    pub view: wgpu::TextureView,
    pub size: (u32, u32),
    /// Compose bind group sampling this texture.
    pub bind: wgpu::BindGroup,
}

#[derive(Debug)]
pub struct Compositor {
    format: wgpu::TextureFormat,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    tex_pipe: wgpu::RenderPipeline,
    border_pipe: wgpu::RenderPipeline,
}

impl Compositor {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("compose.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/compose.wgsl").into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("compose"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("compose"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pipe = |label, layout: &wgpu::PipelineLayout, fs| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_full"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let tex_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("compose tex"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let border_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("compose border"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let tex_pipe = pipe("compose tex", &tex_layout, "fs_tex");
        let border_pipe = pipe("compose border", &border_layout, "fs_border");
        Self {
            format,
            bgl,
            sampler,
            tex_pipe,
            border_pipe,
        }
    }

    /// `target`, (re)created if it is missing or the wrong size. Allocates only on a change.
    pub fn ensure<'a>(
        &self,
        device: &wgpu::Device,
        target: &'a mut Option<ViewTarget>,
        size: (u32, u32),
        label: &str,
    ) -> &'a ViewTarget {
        let size = (size.0.max(1), size.1.max(1));
        if target.as_ref().is_none_or(|t| t.size != size) {
            let view = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            tracing::debug!(label, ?size, "view target");
            *target = Some(ViewTarget { view, size, bind });
        }
        target.as_ref().expect("just ensured")
    }

    /// The texture + sampler layout of [`ViewTarget::bind`] (the world view's laptop screen
    /// samples the real view through it).
    pub fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.bgl
    }

    /// Draw `main` over the whole surface and, if given, `inset` into `(content, border)`.
    pub fn compose(
        &self,
        enc: &mut wgpu::CommandEncoder,
        surface: &wgpu::TextureView,
        surface_size: (u32, u32),
        main: &ViewTarget,
        inset: Option<(&ViewTarget, Rect, Rect)>,
    ) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("compose"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: surface,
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
        let blit = |pass: &mut wgpu::RenderPass<'_>, r: Rect, src: Option<&ViewTarget>| {
            pass.set_viewport(r.x as f32, r.y as f32, r.w as f32, r.h as f32, 0.0, 1.0);
            pass.set_scissor_rect(r.x, r.y, r.w, r.h);
            match src {
                Some(t) => {
                    pass.set_pipeline(&self.tex_pipe);
                    pass.set_bind_group(0, &t.bind, &[]);
                }
                None => pass.set_pipeline(&self.border_pipe),
            }
            pass.draw(0..3, 0..1);
        };
        blit(&mut pass, Rect::full(surface_size), Some(main));
        if let Some((t, content, border)) = inset {
            blit(&mut pass, border, None);
            blit(&mut pass, content, Some(t));
        }
    }
}
