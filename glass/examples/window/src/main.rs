//! glass-window — the glass demo client: a lit 3D box room seen through the monitor as if it
//! were a pane of glass (Kooima off-axis projection driven by the viewer's eye position).

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use glam::Vec3;
use glass_window::offaxis::Screen;
use glass_window::scene::Scene;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

mod capture;
mod gpu;
mod render;

/// Uncalibrated default until `[screen]` config lands (T6): the M2 Air 13.6" panel from its
/// spec, 2560x1600 px at 224 ppi = 290.3 x 181.4 mm. The panel's EDID is empty.
const DEFAULT_SCREEN: Screen = Screen {
    w_m: 0.2903,
    h_m: 0.1814,
};

#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Start in a window instead of borderless fullscreen.
    #[arg(long)]
    windowed: bool,
    /// Swapchain frame latency (wgpu `desired_maximum_frame_latency`; images = N + 1).
    #[arg(long, default_value_t = 1)]
    frame_latency: u32,
    /// Exit after this many seconds (for scripted runs and screenshots).
    #[arg(long)]
    exit_after: Option<f64>,
    /// Read the presented frame back and write it as PPM (works on a locked/headless session).
    #[arg(long)]
    capture: Option<std::path::PathBuf>,
    /// Seconds after start at which `--capture` grabs a frame.
    #[arg(long, default_value_t = 1.0)]
    capture_at: f64,
    /// Fixed eye position X Y Z in metres (screen frame; +Z toward the viewer).
    #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], default_values_t = [0.0, 0.0, 0.6])]
    eye: Vec<f32>,
    /// MSAA sample count (1 or 4).
    #[arg(long, default_value_t = 4, value_parser = parse_msaa)]
    msaa: u32,
    /// Disable the shadow pass.
    #[arg(long)]
    no_shadows: bool,
}

#[derive(Debug)]
struct App {
    args: Args,
    gpu: Option<gpu::Gpu>,
    renderer: Option<render::Renderer>,
    scene: Scene,
    started: Instant,
    error: Option<anyhow::Error>,
    captured: bool,
}

impl App {
    fn render(&mut self) {
        let (Some(gpu), Some(renderer)) = (self.gpu.as_mut(), self.renderer.as_mut()) else {
            return;
        };
        let Some(frame) = gpu.acquire() else { return };
        let t = self.started.elapsed().as_secs_f32();
        self.scene.animate(t);
        let eye = Vec3::from_slice(&self.args.eye);
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        renderer.render(&gpu.queue, &mut enc, &view, &self.scene, eye, t);
        let want_capture = !self.captured
            && self.args.capture.is_some()
            && self.started.elapsed().as_secs_f64() >= self.args.capture_at;
        let readback = if want_capture && gpu.can_capture {
            match capture::Readback::record(&gpu.device, &mut enc, &frame.texture) {
                Ok(r) => Some(r),
                Err(e) => {
                    tracing::error!("{e:#}");
                    None
                }
            }
        } else {
            if want_capture {
                tracing::error!("surface does not allow COPY_SRC; cannot --capture");
            }
            None
        };
        if want_capture {
            self.captured = true;
        }
        gpu.queue.submit([enc.finish()]);
        gpu.window.pre_present_notify();
        gpu.queue.present(frame); // wgpu 31: presentation moved to Queue
        if let (Some(r), Some(path)) = (readback, &self.args.capture)
            && let Err(e) = r.write_ppm(&gpu.device, path)
        {
            tracing::error!("capture: {e:#}");
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes().with_title("glass-window");
        if !self.args.windowed {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.error = Some(e.into());
                event_loop.exit();
                return;
            }
        };
        // Key Fact check (Plan 03 T1): can a Wayland client read its own position?
        match window.outer_position() {
            Ok(p) => tracing::info!(x = p.x, y = p.y, "outer_position supported"),
            Err(e) => tracing::info!("outer_position unsupported: {e}"),
        }
        match gpu::Gpu::new(window, self.args.frame_latency) {
            Ok(g) => {
                g.window
                    .set_title(&format!("glass-window | {}", g.adapter_info.name));
                let opts = render::Options {
                    msaa: self.args.msaa,
                    shadows: !self.args.no_shadows,
                };
                tracing::info!(?opts, screen = ?self.scene.screen, "renderer");
                self.renderer = Some(render::Renderer::new(
                    &g.device,
                    g.config.format,
                    g.config.width,
                    g.config.height,
                    &self.scene,
                    opts,
                ));
                g.window.request_redraw();
                self.gpu = Some(g);
            }
            Err(e) => {
                self.error = Some(e);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(g) = self.gpu.as_mut() {
                    g.resize(size.width, size.height);
                    if let Some(r) = self.renderer.as_mut() {
                        r.resize(&g.device, g.config.width, g.config.height);
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => match logical_key.as_ref() {
                Key::Named(NamedKey::Escape) => event_loop.exit(),
                Key::Character(c) if c.eq_ignore_ascii_case("f") => {
                    if let Some(g) = &self.gpu {
                        let fs = g.window.fullscreen().is_some();
                        g.window
                            .set_fullscreen((!fs).then_some(Fullscreen::Borderless(None)));
                    }
                }
                _ => {}
            },
            WindowEvent::RedrawRequested => self.render(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(limit) = self.args.exit_after
            && self.started.elapsed() >= Duration::from_secs_f64(limit)
        {
            event_loop.exit();
            return;
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }
}

fn parse_msaa(s: &str) -> Result<u32, String> {
    match s {
        "1" => Ok(1),
        "4" => Ok(4),
        _ => Err(format!("--msaa must be 1 or 4, got {s:?}")),
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                tracing_subscriber::EnvFilter::new("info,wgpu_core=warn,wgpu_hal=warn")
            }),
        )
        .init();
    let args = Args::parse();
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        args,
        gpu: None,
        renderer: None,
        scene: Scene::new(DEFAULT_SCREEN),
        started: Instant::now(),
        error: None,
        captured: false,
    };
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(e) => Err(e),
        None => {
            if let Some(g) = &app.gpu {
                tracing::info!(
                    acquired = g.acquired,
                    skipped_timeout_occluded_outdated_validation = ?g.skipped,
                    "exit"
                );
            }
            Ok(())
        }
    }
}
