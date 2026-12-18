//! The console overlay pass (Plan 10): draws [`glass_window::console`]'s quads last on the
//! surface, alpha-blended, with the font8x8 ASCII bitmaps packed into the uniform buffer.

use bytemuck::{Pod, Zeroable};
use glass_window::console::GlyphInst;
use wgpu::util::DeviceExt as _;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct OverlayGpu {
    screen: [f32; 4],
    font: [[u32; 4]; 48],
}

/// font8x8's ASCII 0x20..0x7F rows (8 bytes per glyph), packed little-endian, 4 bytes per u32.
fn packed_font() -> [[u32; 4]; 48] {
    let mut bytes = [0u8; 768];
    for (i, glyph) in font8x8::legacy::BASIC_LEGACY[0x20..0x80].iter().enumerate() {
        bytes[i * 8..i * 8 + 8].copy_from_slice(glyph);
    }
    let mut out = [[0u32; 4]; 48];
    for (w, chunk) in bytes.chunks_exact(4).enumerate() {
        out[w / 4][w % 4] = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    out
}

#[derive(Debug)]
pub struct Overlay {
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    pipe: wgpu::RenderPipeline,
    inst: wgpu::Buffer,
    /// Instances `inst` holds.
    cap: usize,
    font: [[u32; 4]; 48],
    screen: (u32, u32),
}

impl Overlay {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlay.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/overlay.wgsl").into()),
        });
        let font = packed_font();
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("overlay"),
            contents: bytemuck::bytes_of(&OverlayGpu {
                screen: [1.0, 1.0, 0.0, 0.0],
                font,
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("overlay"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Uint32];
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("overlay"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_quad"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GlyphInst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attrs,
                })],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_quad"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let cap = 256;
        Self {
            uniform,
            bind,
            pipe,
            inst: Self::inst_buffer(device, cap),
            cap,
            font,
            screen: (0, 0),
        }
    }

    fn inst_buffer(device: &wgpu::Device, cap: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("overlay quads"),
            size: (cap * std::mem::size_of::<GlyphInst>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Draw `quads` over `surface` (already holding the frame). No-op when `quads` is empty.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        surface: &wgpu::TextureView,
        size: (u32, u32),
        quads: &[GlyphInst],
    ) {
        if quads.is_empty() {
            return;
        }
        if quads.len() > self.cap {
            self.cap = quads.len().next_power_of_two();
            self.inst = Self::inst_buffer(device, self.cap);
        }
        if size != self.screen {
            self.screen = size;
            queue.write_buffer(
                &self.uniform,
                0,
                bytemuck::bytes_of(&OverlayGpu {
                    screen: [size.0 as f32, size.1 as f32, 0.0, 0.0],
                    font: self.font,
                }),
            );
        }
        queue.write_buffer(&self.inst, 0, bytemuck::cast_slice(quads));
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: surface,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipe);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.inst.slice(..));
        pass.draw(0..6, 0..quads.len() as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shader's unpacking (byte i of the 768 = word i/4, shift (i%4)*8) gives back the rows.
    #[test]
    fn overlay_font_packing_round_trips() {
        let f = packed_font();
        let row = |glyph: u32, r: u32| {
            let byte_i = (glyph - 32) * 8 + r;
            let word_i = byte_i / 4;
            (f[(word_i / 4) as usize][(word_i % 4) as usize] >> ((byte_i % 4) * 8)) & 0xFF
        };
        for g in 0x20..0x80u32 {
            for r in 0..8 {
                assert_eq!(
                    row(g, r) as u8,
                    font8x8::legacy::BASIC_LEGACY[g as usize][r as usize]
                );
            }
        }
        assert_eq!(std::mem::size_of::<OverlayGpu>(), 16 + 768);
        assert_eq!(std::mem::size_of::<GlyphInst>(), 48);
    }
}
