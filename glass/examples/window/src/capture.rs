//! Read a rendered frame back from the GPU and write it as binary PPM (P6). Used by `--capture`
//! to look at what the renderer produced even when the display cannot be screenshotted (e.g. a
//! locked session).

use std::io::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};

/// wgpu requires `bytes_per_row` to be a multiple of 256 for texture→buffer copies.
pub fn padded_row(width: u32) -> u32 {
    let unpadded = width * 4;
    unpadded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

/// A pending readback: record the copy now, write the file after the submit.
#[derive(Debug)]
pub struct Readback {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    row: u32,
    bgra: bool,
}

impl Readback {
    /// Record a copy of `texture` (4-byte RGBA/BGRA 8-bit, `COPY_SRC`) into a new buffer.
    pub fn record(
        device: &wgpu::Device,
        enc: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
    ) -> Result<Self> {
        use wgpu::TextureFormat::*;
        let bgra = match texture.format() {
            Bgra8Unorm | Bgra8UnormSrgb => true,
            Rgba8Unorm | Rgba8UnormSrgb => false,
            f => bail!("capture: unsupported format {f:?}"),
        };
        let (width, height) = (texture.width(), texture.height());
        let row = padded_row(width);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture"),
            size: row as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        Ok(Self {
            buffer,
            width,
            height,
            row,
            bgra,
        })
    }

    /// Wait for the GPU, map, and write `path` as PPM. Call after the copy was submitted.
    pub fn write_ppm(self, device: &wgpu::Device, path: &Path) -> Result<()> {
        self.buffer.map_async(wgpu::MapMode::Read, .., |r| {
            if let Err(e) = r {
                tracing::error!("capture map failed: {e}");
            }
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .context("waiting for the capture copy")?;
        let data = self
            .buffer
            .get_mapped_range(..)
            .context("mapping the capture buffer")?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let mut out = Vec::with_capacity((self.width * self.height * 3) as usize + 32);
        write!(out, "P6\n{} {}\n255\n", self.width, self.height)?;
        for y in 0..self.height as usize {
            let line = &data[y * self.row as usize..][..self.width as usize * 4];
            for px in line.chunks_exact(4) {
                if self.bgra {
                    out.extend_from_slice(&[px[2], px[1], px[0]]);
                } else {
                    out.extend_from_slice(&px[..3]);
                }
            }
        }
        std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
        tracing::info!(path = %path.display(), self.width, self.height, "captured frame");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_padding() {
        assert_eq!(padded_row(64), 256);
        assert_eq!(padded_row(65), 512);
        assert_eq!(padded_row(2560), 10240);
        assert_eq!(padded_row(1), 256);
    }
}
