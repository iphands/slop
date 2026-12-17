//! wgpu device + surface, configured for the lowest presentation latency the surface offers.

use std::sync::Arc;

use anyhow::{Context, Result};
use winit::window::Window;

/// Lowest-latency present mode the surface actually supports. `Mailbox`/`Immediate` panic at
/// configure time when unsupported (`wgpu-types-31.0.1/src/surface.rs:832`), so never assume.
pub fn choose_present_mode(available: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    use wgpu::PresentMode::*;
    [Mailbox, Immediate, Fifo]
        .into_iter()
        .find(|m| available.contains(m))
        .unwrap_or(Fifo) // Fifo is the one mode every surface must support
}

/// Prefer an sRGB surface format, so shaders write linear colour and the hardware encodes.
pub fn choose_format(available: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    available
        .iter()
        .copied()
        .find(|f| f.remove_srgb_suffix() != *f) // wgpu 31 has no is_srgb()
        .or_else(|| available.first().copied())
}

#[derive(Debug)]
pub struct Gpu {
    pub window: Arc<Window>,
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub adapter_info: wgpu::AdapterInfo,
    /// The swapchain texture can be copied out (`--capture`).
    pub can_capture: bool,
    /// Frames acquired, and acquisitions skipped by reason: [timeout, occluded, outdated/lost, validation].
    pub acquired: u64,
    pub skipped: [u64; 4],
    /// The last acquire was Suboptimal: reconfigure once that frame is presented.
    reconfigure_after_present: bool,
}

impl Gpu {
    pub fn new(window: Arc<Window>, frame_latency: u32) -> Result<Self> {
        let mut desc = wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(
            Arc::clone(&window),
        ));
        if std::env::var_os("WGPU_BACKEND").is_none() {
            desc.backends = wgpu::Backends::VULKAN; // the Asahi/NVIDIA path; GL only by request
        }
        let instance = wgpu::Instance::new(desc);
        let surface = instance
            .create_surface(Arc::clone(&window))
            .context("creating the window surface")?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: Some(&surface),
            apply_limit_buckets: false, // trusted native app: use the adapter's real limits
        }))
        .context("no GPU adapter can present to this window")?;
        let adapter_info = adapter.get_info();
        tracing::info!(
            name = %adapter_info.name,
            backend = ?adapter_info.backend,
            device_type = ?adapter_info.device_type,
            driver = %adapter_info.driver,
            driver_info = %adapter_info.driver_info,
            "adapter"
        );
        if adapter_info.device_type == wgpu::DeviceType::Cpu {
            tracing::warn!("software rasteriser selected — frame times will not be representative");
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("glass-window"),
            ..Default::default()
        }))
        .context("requesting a device")?;

        let caps = surface.get_capabilities(&adapter);
        let present_mode = choose_present_mode(&caps.present_modes);
        let format = choose_format(&caps.formats).context("surface reports no formats")?;
        tracing::info!(
            available = ?caps.present_modes,
            chosen = ?present_mode,
            ?format,
            frame_latency,
            "present mode"
        );
        let can_capture = caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if can_capture {
            usage |= wgpu::TextureUsages::COPY_SRC;
        }
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage,
            format,
            color_space: Default::default(),
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            desired_maximum_frame_latency: frame_latency,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&device, &config);
        Ok(Self {
            window,
            surface,
            device,
            queue,
            config,
            adapter_info,
            can_capture,
            acquired: 0,
            skipped: [0; 4],
            reconfigure_after_present: false,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return; // minimised
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.reconfigure_after_present = false; // just done
    }

    /// Call after presenting the frame from [`Gpu::acquire`]: applies a reconfigure that a
    /// Suboptimal acquire deferred.
    pub fn after_present(&mut self) {
        if std::mem::take(&mut self.reconfigure_after_present) {
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// The next swapchain texture, reconfiguring on Outdated/Lost/Suboptimal. `None` = skip
    /// this frame.
    pub fn acquire(&mut self) -> Option<wgpu::SurfaceTexture> {
        let t = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => Some(t),
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                // Present this one, reconfigure for the next — but only after presenting:
                // `configure` destroys the texture we hold (wgpu-core-31.0.1/src/instance.rs:880),
                // and the next `create_view` on it is a fatal validation error. Seen on X11 when
                // toggling fullscreen (Mesa reports the resized swapchain as suboptimal).
                self.reconfigure_after_present = true;
                Some(t)
            }
            wgpu::CurrentSurfaceTexture::Timeout => {
                self.skipped[0] += 1;
                None
            }
            wgpu::CurrentSurfaceTexture::Occluded => {
                self.skipped[1] += 1;
                None
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.skipped[2] += 1;
                self.surface.configure(&self.device, &self.config);
                None
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                self.skipped[3] += 1;
                tracing::error!("surface validation error");
                None
            }
        };
        self.acquired += t.is_some() as u64;
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::PresentMode::*;

    #[test]
    fn present_mode_preference() {
        assert_eq!(choose_present_mode(&[Fifo, Mailbox, Immediate]), Mailbox);
        assert_eq!(choose_present_mode(&[Fifo, Immediate]), Immediate);
        assert_eq!(choose_present_mode(&[Fifo]), Fifo);
        assert_eq!(choose_present_mode(&[]), Fifo);
    }

    #[test]
    fn prefers_srgb() {
        use wgpu::TextureFormat::*;
        assert_eq!(
            choose_format(&[Bgra8Unorm, Bgra8UnormSrgb]),
            Some(Bgra8UnormSrgb)
        );
        assert_eq!(choose_format(&[Rgba16Float]), Some(Rgba16Float));
        assert_eq!(choose_format(&[]), None);
    }
}
