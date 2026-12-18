//! glass-window — the glass demo client: a lit 3D box room seen through the monitor as if it
//! were a pane of glass (Kooima off-axis projection driven by the viewer's eye position).

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use clap::Parser;
use glam::Vec3;
use glass_window::config;
use glass_window::eye::{self as eyemath, Ema};
use glass_window::input;
use glass_window::scene::Scene;
use glass_window::stats::Samples;
use glass_window::view::{Layout, ViewKey, ViewKind, inset_rect};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::platform::wayland::EventLoopBuilderExtWayland as _;
use winit::platform::x11::EventLoopBuilderExtX11 as _;
use winit::window::{Fullscreen, Window, WindowId};

mod capture;
mod compose;
mod gpu;
mod overlay;
mod render;
mod render_world;

#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Start in a window instead of borderless fullscreen.
    #[arg(long)]
    windowed: bool,
    /// Run under X11 (XWayland) instead of Wayland. Default: Wayland whenever a compositor
    /// answers (even if this shell lacks WAYLAND_DISPLAY), X11 only as the fallback.
    #[arg(long)]
    x11: bool,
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
    /// Fixed eye position X Y Z in metres (screen frame; +Z toward the viewer); disables input.
    #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], allow_negative_numbers = true)]
    eye: Option<Vec<f32>>,
    /// Start with the mouse as the eye source (M toggles at run time).
    #[arg(long)]
    mouse: bool,
    /// Use the tracker's latest viewpoint as-is (no extrapolation to the expected present time).
    #[arg(long)]
    no_predict: bool,
    /// MSAA sample count (1 or 4).
    #[arg(long, default_value_t = 4, value_parser = parse_msaa)]
    msaa: u32,
    /// Disable the shadow pass.
    #[arg(long)]
    no_shadows: bool,
    /// Config file with a `[screen]` section (default: ./glass.toml, then
    /// $XDG_CONFIG_HOME/glass/glass.toml).
    #[arg(long)]
    config: Option<std::path::PathBuf>,
    /// Visible panel size in millimetres (overrides the config file).
    #[arg(long, num_args = 2, value_names = ["W", "H"])]
    screen_mm: Option<Vec<f32>>,
    /// Overlay a 1 cm grid on the glass plane (hold a ruler to the screen to check the size).
    #[arg(long)]
    debug_grid: bool,
    /// Starting view: real, world (third-person debug view), pip (real main, world inset) or
    /// pip-swapped. Keys at run time: 1 real, 2 world, P PiP on/off, Tab swap.
    #[arg(long, default_value = "real", value_parser = Layout::parse)]
    view: Layout,
    /// Benchmark: run fullscreen for this many seconds, then print frame-time stats and exit
    /// (start `glassd --fake` first so the eye path is exercised).
    #[arg(long, value_name = "SECONDS")]
    bench: Option<f64>,
    /// World view: draw the webcam's cyan FOV cone (off by default; key C toggles it).
    #[arg(long)]
    webcam_cone: bool,
    /// Start with the key help open in the on-screen console (H toggles it).
    #[arg(long)]
    show_keys: bool,
    /// Start with the upper-left stats line hidden (S toggles it).
    #[arg(long)]
    no_stats: bool,
    /// Glass-to-glass test (Plan 12): flash the whole window black/white and write each change
    /// as a `t_present_ns,level` CSV line (`CLOCK_MONOTONIC`, after present returns). Pair it with
    /// `glass-probe --luma-log` and `tools/g2g.py`.
    #[arg(long, value_name = "CSV")]
    flash_log: Option<std::path::PathBuf>,
    /// Flash: time between changes (ms), plus 0–100 ms of pseudo-random jitter.
    #[arg(long, default_value_t = 300.0)]
    flash_ms: f64,
    /// Damp the eye's distance: z' = z_ref + G·(z − z_ref). 1 = true window (default), 0.3–0.5
    /// calms the zoom when leaning in/out, 0 pins it. Overrides `[window] z_gain`; keys [ / ]
    /// step it by 0.1 at run time.
    #[arg(long, value_name = "G", value_parser = parse_z_gain)]
    z_gain: Option<f32>,
    /// Distance (mm) at which --z-gain changes nothing. Overrides `[window] z_ref_mm`
    /// (default 600); R sets it to the current eye distance.
    #[arg(long, value_name = "MM", value_parser = parse_z_ref_mm)]
    z_ref_mm: Option<f32>,
    /// Damp the sideways / up-down slide caused by turning or nodding the head. 1 = true window,
    /// 0 = only moving the head shifts the view (default 0.4). Overrides `[window] turn_gain`; keys
    /// , / . step it by 0.1 at run time.
    #[arg(long, value_name = "G", value_parser = parse_turn_gain)]
    turn_gain: Option<f32>,
}

/// `--flash-log` state: the current level, when it next flips, and the CSV.
#[derive(Debug)]
struct Flash {
    log: std::io::BufWriter<std::fs::File>,
    white: bool,
    next_s: f64,
    period_s: f64,
    rng: u64,
    /// The level changed in the frame being presented: log it after present returns.
    pending: bool,
}

impl Flash {
    /// 0..1, xorshift64.
    fn jitter(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[derive(Debug)]
struct App {
    args: Args,
    gpu: Option<gpu::Gpu>,
    renderer: Option<render::Renderer>,
    /// Offscreen views + compose pass, for every layout but `Full(Real)` (which renders
    /// straight to the surface, as before Plan 07).
    compositor: Option<compose::Compositor>,
    real_target: Option<compose::ViewTarget>,
    world_target: Option<compose::ViewTarget>,
    world_renderer: Option<render_world::WorldRenderer>,
    /// Webcam pose + FOV as glassd assumes them (`[camera]`), drawn by the world view.
    camera: config::CameraGeom,
    scene: Scene,
    /// Physical size of the whole panel (mm) from CLI / config / default.
    panel_mm: (f32, f32),
    eye_src: input::EyeSource,
    /// Distance damping applied to every eye source before rendering (`--z-gain`, `[window]`).
    z_map: eyemath::ZGain,
    last_frame: Option<Instant>,
    frame_ema: Ema,
    cpu_ema: Ema,
    title_at: Instant,
    last_source: Option<input::Source>,
    /// What is on screen (keys 1 / 2 / P / Tab, `--view`).
    layout: Layout,
    /// World view draws the webcam FOV cone (`--webcam-cone`, key C).
    show_cone: bool,
    /// Lower-left on-screen console (Plan 10): key feedback + key help.
    console: glass_window::console::Console,
    console_quads: Vec<glass_window::console::GlyphInst>,
    overlay: Option<overlay::Overlay>,
    /// Upper-left stats line (Plan 10 T4): samples since the last refresh, the current text.
    hud: glass_window::hud::Window,
    hud_text: String,
    hud_at: Instant,
    show_hud: bool,
    flash: Option<Flash>,
    /// CPU frame time (acquire → present returned) and present-to-present interval, ms.
    cpu_ms: Samples,
    present_ms: Samples,
    last_present: Option<Instant>,
    present_ms_last: Option<f32>,
    started: Instant,
    error: Option<anyhow::Error>,
    captured: bool,
}

impl App {
    /// Post a line to the on-screen console (same topic replaces the newest line).
    fn say(&mut self, topic: &'static str, msg: impl Into<String>) {
        let now = self.started.elapsed().as_secs_f64();
        self.console.post(now, topic, msg);
    }

    fn step_z_gain(&mut self, steps: f32) {
        self.z_map.step(steps);
        self.report_z_gain();
    }

    fn step_turn_gain(&mut self, steps: f32) {
        self.eye_src.turn.step(steps);
        let g = self.eye_src.turn.gain;
        let what = match g {
            1.0 => "  (true window)",
            0.0 => "  (turns ignored)",
            _ => "",
        };
        self.say("turn", format!("turn gain {g:.1}{what}"));
        tracing::info!("turn gain (keep it: [window] turn_gain = {g:.1})");
    }

    fn report_z_gain(&mut self) {
        let (g, r) = (self.z_map.gain, self.z_map.z_ref * 1e3);
        let what = if g == 1.0 { "  (true window)" } else { "" };
        self.say("z", format!("z gain {g:.1}  ref {r:.0} mm{what}"));
        tracing::info!(
            gain = self.z_map.gain,
            z_ref_mm = self.z_map.z_ref * 1e3,
            "z gain (keep it: [window] z_gain = {:.1}, z_ref_mm = {:.0})",
            self.z_map.gain,
            self.z_map.z_ref * 1e3
        );
    }

    fn set_layout(&mut self, key: ViewKey) {
        let next = self.layout.on_key(key);
        if next != self.layout {
            self.layout = next;
            tracing::info!(view = next.label(), ?key, "view");
        }
        self.say("view", format!("view: {}", next.label()));
    }

    /// (Re)build the scene and renderer for the window's current physical size, or just resize
    /// the render targets when the physical size did not change.
    fn fit_to_window(&mut self) {
        let Some(g) = self.gpu.as_ref() else { return };
        if self.compositor.is_none() {
            let comp = compose::Compositor::new(&g.device, g.config.format);
            self.world_renderer = Some(render_world::WorldRenderer::new(
                &g.device,
                g.config.format,
                (g.config.width, g.config.height),
                self.args.msaa,
                comp.bind_group_layout(),
            ));
            self.compositor = Some(comp);
            self.overlay = Some(overlay::Overlay::new(&g.device, g.config.format));
        }
        let px = (g.config.width, g.config.height);
        let monitor_px = g
            .window
            .current_monitor()
            .map(|m| (m.size().width, m.size().height))
            .unwrap_or(px);
        let screen = config::window_screen(self.panel_mm, monitor_px, px);
        let same = (screen.w_m - self.scene.screen.w_m).abs() < 5e-5
            && (screen.h_m - self.scene.screen.h_m).abs() < 5e-5;
        match self.renderer.as_mut() {
            // Same physical size: `App::render` sizes every target to its rect each frame
            // (window, inset or half size by layout), so a resize allocates once, not twice.
            Some(_) if same => {}
            _ => {
                self.scene = Scene::new(screen);
                let opts = render::Options {
                    msaa: self.args.msaa,
                    shadows: !self.args.no_shadows,
                    debug_grid: self.args.debug_grid,
                };
                tracing::info!(
                    ?opts,
                    window_px = ?px,
                    ?monitor_px,
                    glass_mm = format_args!("{:.1} x {:.1}", screen.w_m * 1e3, screen.h_m * 1e3),
                    "renderer"
                );
                self.renderer = Some(render::Renderer::new(
                    &g.device,
                    g.config.format,
                    px.0,
                    px.1,
                    &self.scene,
                    opts,
                ));
            }
        }
    }

    fn render(&mut self) {
        let (Some(gpu), Some(renderer)) = (self.gpu.as_mut(), self.renderer.as_mut()) else {
            return;
        };
        let t_start = Instant::now();
        if let Some(prev) = self.last_frame.replace(t_start) {
            self.frame_ema.update((t_start - prev).as_secs_f64());
        }
        let Some(frame) = gpu.acquire() else { return };
        let t_acquired = Instant::now();
        let t = self.started.elapsed().as_secs_f32();
        self.scene.animate(t);
        // Expected time until this frame is on screen: about one frame interval (Mailbox/Fifo).
        let present_delay_ns = (self.frame_ema.get().unwrap_or(1.0 / 60.0) * 1e9) as u64;
        let size = (gpu.config.width, gpu.config.height);
        let sample = match &self.args.eye {
            Some(e) => input::EyeSample {
                eye: Vec3::from_slice(e),
                source: input::Source::Mouse,
                pose_age_ns: None,
                pose: glass_window::world::DummyPose::facing_screen(Vec3::from_slice(e)),
                read_ns: None,
                seq: None,
                packet: None,
            },
            None => self.eye_src.sample(size, present_delay_ns),
        };
        let eye = self.z_map.apply(sample.eye);
        if self.args.eye.is_none() && self.last_source != Some(sample.source) {
            tracing::info!(source = sample.source.label(), %eye, "eye source");
            self.last_source = Some(sample.source);
        }
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        let win = (gpu.config.width, gpu.config.height);
        match (
            self.layout,
            self.compositor.as_ref(),
            self.world_renderer.as_mut(),
        ) {
            (Layout::Full(ViewKind::Real), _, _) | (_, None, _) | (_, _, None) => {
                // The benched default path: straight to the surface, no offscreen copy.
                if renderer.size() != win {
                    renderer.resize(&gpu.device, win.0, win.1);
                }
                renderer.render(&gpu.queue, &mut enc, &view, &self.scene, eye, t);
            }
            (layout, Some(comp), Some(world)) => {
                let (content, border) = inset_rect(win);
                // Each view renders at the size of its rect; the real view still renders (at
                // half size) when only the world view is shown — T6 puts it on the laptop.
                let size_of = |v: ViewKind| {
                    if layout.main() == v {
                        win
                    } else if layout.inset() == Some(v) {
                        (content.w, content.h)
                    } else {
                        (win.0 / 2, win.1 / 2)
                    }
                };
                let real_size = size_of(ViewKind::Real);
                if renderer.size() != real_size {
                    renderer.resize(&gpu.device, real_size.0, real_size.1);
                }
                let rt = comp.ensure(&gpu.device, &mut self.real_target, real_size, "real view");
                renderer.render(&gpu.queue, &mut enc, &rt.view, &self.scene, eye, t);
                let world_size = size_of(ViewKind::World);
                world.show_cone = self.show_cone;
                if world.size() != world_size {
                    world.resize(&gpu.device, world_size.0, world_size.1);
                }
                let wt = comp.ensure(
                    &gpu.device,
                    &mut self.world_target,
                    world_size,
                    "world view",
                );
                world.render(
                    &gpu.queue,
                    &mut enc,
                    &wt.view,
                    &rt.bind,
                    self.scene.screen,
                    self.camera,
                    &sample.pose,
                    eye,
                );
                let (main_t, inset_t) = match layout.main() {
                    ViewKind::Real => (rt, wt),
                    ViewKind::World => (wt, rt),
                };
                comp.compose(
                    &mut enc,
                    &view,
                    win,
                    main_t,
                    layout.inset().map(|_| (inset_t, content, border)),
                );
            }
        }
        // The console and the stats line go on last, over every layout, and before the --capture
        // readback. One draw for both; skipped when neither has anything to show.
        let now_s = self.started.elapsed().as_secs_f64();
        if self.console.is_idle(now_s) {
            self.console_quads.clear();
        } else {
            self.console.layout(now_s, win, &mut self.console_quads);
        }
        if self.show_hud {
            // Stay left of a PiP inset (top-right): its border's left edge bounds the line.
            let avail_w = match self.layout.inset() {
                Some(_) => inset_rect(win).1.x,
                None => win.0,
            };
            glass_window::hud::layout(&self.hud_text, win, avail_w, &mut self.console_quads);
        }
        if let Some(fl) = self.flash.as_mut() {
            if now_s >= fl.next_s {
                fl.white = !fl.white;
                fl.pending = true;
                fl.next_s = now_s + fl.period_s + 0.1 * fl.jitter();
            }
            let v = if fl.white { 1.0 } else { 0.0 };
            self.console_quads.clear();
            self.console_quads.push(glass_window::console::GlyphInst {
                rect: [0.0, 0.0, win.0 as f32, win.1 as f32],
                color: [v, v, v, 1.0],
                glyph: glass_window::console::SOLID,
                _pad: [0; 3],
            });
        }
        if let Some(ov) = self.overlay.as_mut()
            && !self.console_quads.is_empty()
        {
            ov.draw(
                &gpu.device,
                &gpu.queue,
                &mut enc,
                &view,
                win,
                &self.console_quads,
            );
        }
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
        gpu.after_present();
        if let Some(fl) = self.flash.as_mut()
            && fl.pending
        {
            fl.pending = false;
            let t = glass_client::now_monotonic_ns();
            // Flushed per edge (~3/s) so the CSV is complete however the window exits.
            if let Err(e) =
                writeln!(fl.log, "{t},{}", u8::from(fl.white)).and_then(|()| fl.log.flush())
            {
                tracing::error!("flash log: {e}");
            }
        }
        let now = Instant::now();
        let cpu = (now - t_start).as_secs_f64() * 1e3;
        self.cpu_ms.push(cpu as f32);
        self.present_ms_last = self.last_present.replace(now).map(|prev| {
            let ms = (now - prev).as_secs_f32() * 1e3;
            self.present_ms.push(ms);
            ms
        });
        let cpu_ms = self.cpu_ema.update(cpu);
        let ms = |ns: u64| ns as f32 / 1e6;
        self.hud.push(&glass_window::hud::FrameSample {
            frame_ms: self.present_ms_last,
            acquire_ms: (t_acquired - t_start).as_secs_f32() * 1e3,
            draw_ms: (now - t_acquired).as_secs_f32() * 1e3,
            read_us: sample.read_ns.map(|ns| ns as f32 / 1e3),
            packet: sample
                .packet
                .map(|p| (ms(p.cap_to_pub_ns), ms(p.pub_to_read_ns), p.cam_fps)),
            age_ms: sample.pose_age_ns.map(ms),
        });
        let hud_elapsed = self.hud_at.elapsed().as_secs_f64();
        if hud_elapsed >= glass_window::hud::REFRESH_S {
            self.hud_at = Instant::now();
            let source = if self.args.eye.is_some() {
                "fixed"
            } else {
                sample.source.label()
            };
            self.hud.finish(
                hud_elapsed,
                &[source, self.layout.label()],
                &mut self.hud_text,
            );
        }
        if self.title_at.elapsed() >= Duration::from_millis(250) {
            self.title_at = Instant::now();
            let fps = self.frame_ema.get().map_or(0.0, |dt| 1.0 / dt);
            let pose = sample
                .pose_age_ns
                .map_or("-".to_string(), |ns| format!("{:.1} ms", ns as f64 / 1e6));
            let source = if self.args.eye.is_some() {
                "fixed"
            } else {
                sample.source.label()
            };
            let d = &sample.pose;
            tracing::debug!(
                tracked = d.tracked,
                head = %d.head_pos,
                quat = %d.head_quat,
                eye_l = %d.eye_l,
                eye_r = %d.eye_r,
                "dummy pose"
            );
            let zg = if self.z_map.gain == 1.0 {
                String::new()
            } else {
                format!(
                    " | z gain {:.1} @ {:.0} mm",
                    self.z_map.gain,
                    self.z_map.z_ref * 1e3
                )
            };
            let tg = match self.eye_src.turn.gain {
                1.0 => String::new(),
                g => format!(" | turn gain {g:.1}"),
            };
            gpu.window.set_title(&format!(
                "glass-window | {fps:.0} fps | {cpu_ms:.1} ms | pose {pose} | {source} | {}{zg}{tg}",
                self.layout.label()
            ));
        }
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
                g.window.request_redraw();
                self.gpu = Some(g);
                self.fit_to_window();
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
                }
                self.fit_to_window();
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
                Key::Character(c) if c.eq_ignore_ascii_case("m") => {
                    self.eye_src.toggle_mouse();
                    let msg = match self.eye_src.mode {
                        input::Mode::Mouse => "eye source: mouse",
                        input::Mode::Auto => "eye source: tracker (mouse if no glassd)",
                    };
                    self.say("source", msg);
                }
                Key::Character(c) if c.eq_ignore_ascii_case("r") => {
                    self.eye_src.recenter();
                    self.z_map.z_ref = self.eye_src.last_raw().z;
                    self.say("recenter", "recentered: you are straight ahead");
                    self.report_z_gain();
                }
                Key::Character(c) if c.eq_ignore_ascii_case("c") => {
                    self.show_cone = !self.show_cone;
                    tracing::info!(on = self.show_cone, "webcam cone (world view)");
                    let on = if self.show_cone { "on" } else { "off" };
                    self.say("cone", format!("webcam cone: {on}"));
                }
                Key::Character(c) if c.eq_ignore_ascii_case("h") => {
                    self.console.toggle_help();
                }
                Key::Character(c) if c.eq_ignore_ascii_case("s") => {
                    self.show_hud = !self.show_hud;
                    let on = if self.show_hud { "on" } else { "off" };
                    self.say("stats", format!("stats line: {on}"));
                }
                Key::Character("[") => self.step_z_gain(-1.0),
                Key::Character("]") => self.step_z_gain(1.0),
                Key::Character(",") => self.step_turn_gain(-1.0),
                Key::Character(".") => self.step_turn_gain(1.0),
                Key::Character("1") => self.set_layout(ViewKey::Real),
                Key::Character("2") => self.set_layout(ViewKey::World),
                Key::Character(c) if c.eq_ignore_ascii_case("p") => self.set_layout(ViewKey::Pip),
                Key::Named(NamedKey::Tab) => self.set_layout(ViewKey::Swap),
                Key::Character(c) if c.eq_ignore_ascii_case("f") => {
                    if let Some(g) = &self.gpu {
                        let fs = g.window.fullscreen().is_some();
                        g.window
                            .set_fullscreen((!fs).then_some(Fullscreen::Borderless(None)));
                        self.say(
                            "fullscreen",
                            if fs {
                                "fullscreen: off"
                            } else {
                                "fullscreen: on"
                            },
                        );
                    }
                }
                _ => {}
            },
            WindowEvent::CursorMoved { position, .. } => {
                self.eye_src.cursor = Some((position.x, position.y));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 40.0) as f32,
                };
                self.eye_src.mouse_z = eyemath::scroll_z(self.eye_src.mouse_z, lines);
                let z = self.eye_src.mouse_z;
                self.say("wheel", format!("mouse eye distance {z:.2} m"));
            }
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

/// Build the event loop on Wayland whenever a compositor answers; X11 only as the fallback
/// (`glass_window::platform::choose`).
fn event_loop(force_x11: bool) -> Result<EventLoop<()>> {
    use glass_window::platform::{Backend, choose};
    let display = std::env::var("WAYLAND_DISPLAY").ok();
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from);
    let backend = choose(
        force_x11,
        display.as_deref(),
        std::env::var_os("WAYLAND_SOCKET").is_some(),
        runtime.as_deref(),
    );
    let mut builder = EventLoop::builder();
    match &backend {
        Backend::Wayland { adopt } => {
            if let Some(name) = adopt {
                tracing::info!(
                    "WAYLAND_DISPLAY is not set in this shell (an old tmux pane?); using the \
                     compositor at {name}"
                );
                // SAFETY: still single-threaded — nothing has spawned a thread yet (the tracing
                // subscriber writes synchronously; the event loop, GPU and socket come later).
                unsafe { std::env::set_var("WAYLAND_DISPLAY", name) };
            }
            builder.with_wayland();
        }
        Backend::X11 { reason } => {
            tracing::warn!("windowing on X11 (XWayland): {reason}");
            builder.with_x11();
        }
    }
    let event_loop = builder.build()?;
    let name = if matches!(backend, Backend::Wayland { .. }) {
        "wayland"
    } else {
        "x11"
    };
    tracing::info!(backend = name, "windowing backend");
    Ok(event_loop)
}

fn parse_msaa(s: &str) -> Result<u32, String> {
    match s {
        "1" => Ok(1),
        "4" => Ok(4),
        _ => Err(format!("--msaa must be 1 or 4, got {s:?}")),
    }
}

fn parse_z_gain(s: &str) -> Result<f32, String> {
    let g: f32 = s.parse().map_err(|e| format!("{s:?}: {e}"))?;
    eyemath::check_z_gain(g)
}

fn parse_turn_gain(s: &str) -> Result<f32, String> {
    let g: f32 = s.parse().map_err(|e| format!("{s:?}: {e}"))?;
    eyemath::check_turn_gain(g)
}

fn parse_z_ref_mm(s: &str) -> Result<f32, String> {
    let mm: f32 = s.parse().map_err(|e| format!("{s:?}: {e}"))?;
    eyemath::check_z_ref(mm * 1e-3).map(|_| mm)
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                tracing_subscriber::EnvFilter::new("info,wgpu_core=warn,wgpu_hal=warn")
            }),
        )
        .with_writer(std::io::stderr) // stdout carries the --bench stats
        .init();
    let mut args = Args::parse();
    if let Some(secs) = args.bench {
        args.exit_after = Some(secs);
        args.windowed = false;
    }
    let event_loop = event_loop(args.x11)?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let cli_mm = args.screen_mm.as_ref().map(|v| (v[0], v[1]));
    let (panel_mm, origin) =
        config::resolve_mm(cli_mm, args.config.as_deref()).map_err(anyhow::Error::msg)?;
    match &origin {
        config::Origin::Uncalibrated => tracing::warn!(
            "screen size UNCALIBRATED: using {:.1} x {:.1} mm (M2 Air spec); set [screen] in \
             glass.toml or pass --screen-mm, then check with --debug-grid and a ruler",
            panel_mm.0,
            panel_mm.1
        ),
        o => tracing::info!(?o, "screen {:.1} x {:.1} mm", panel_mm.0, panel_mm.1),
    }
    let (camera, camera_from) =
        config::resolve_camera(args.config.as_deref()).map_err(anyhow::Error::msg)?;
    tracing::info!(
        hfov_deg = camera.hfov_deg,
        offset_mm = %(camera.offset_m * 1e3),
        tilt_deg = camera.tilt_rad.to_degrees(),
        configured = camera.configured,
        from = ?camera_from,
        "webcam geometry (world view)"
    );
    let (tuning, tuning_from) =
        config::resolve_view_tuning(args.config.as_deref()).map_err(anyhow::Error::msg)?;
    let (mut z_map, mut turn) = (tuning.z, tuning.turn);
    if let Some(g) = args.turn_gain {
        turn.gain = g;
    }
    tracing::info!(
        gain = turn.gain,
        pivot_to_eyes_mm = %(turn.pivot_to_eyes * 1e3),
        from = ?tuning_from,
        "turn gain (1 = true window)"
    );
    let eye_src = input::EyeSource::new(
        if args.mouse {
            input::Mode::Mouse
        } else {
            input::Mode::Auto
        },
        !args.no_predict,
        turn,
    );
    if let Some(g) = args.z_gain {
        z_map.gain = g;
    }
    if let Some(mm) = args.z_ref_mm {
        z_map.z_ref = mm * 1e-3;
    }
    tracing::info!(
        gain = z_map.gain,
        z_ref_mm = z_map.z_ref * 1e3,
        from = ?tuning_from,
        "z gain (1 = true window)"
    );
    let start_layout = args.view;
    let show_cone = args.webcam_cone;
    let mut console = glass_window::console::Console::new();
    console.push(0.0, "H: keys");
    console.set_help(args.show_keys);
    let show_hud = !args.no_stats;
    let flash = match &args.flash_log {
        Some(p) => {
            let f = std::fs::File::create(p).with_context(|| format!("create {}", p.display()))?;
            let mut log = std::io::BufWriter::new(f);
            writeln!(log, "t_present_ns,level")?;
            tracing::info!(path = %p.display(), period_ms = args.flash_ms, "flash test");
            Some(Flash {
                log,
                white: false,
                next_s: 1.0, // let the window settle first
                period_s: args.flash_ms / 1e3,
                rng: glass_client::now_monotonic_ns() | 1,
                pending: false,
            })
        }
        None => None,
    };
    tracing::info!(view = start_layout.label(), "view");
    let mut app = App {
        args,
        gpu: None,
        renderer: None,
        compositor: None,
        real_target: None,
        world_target: None,
        world_renderer: None,
        camera,
        scene: Scene::new(glass_window::offaxis::Screen {
            w_m: panel_mm.0 * 1e-3,
            h_m: panel_mm.1 * 1e-3,
        }),
        panel_mm,
        eye_src,
        z_map,
        last_frame: None,
        frame_ema: Ema::new(0.1),
        cpu_ema: Ema::new(0.1),
        title_at: Instant::now(),
        last_source: None,
        layout: start_layout,
        show_cone,
        console,
        console_quads: Vec::new(),
        hud: glass_window::hud::Window::default(),
        hud_text: String::new(),
        hud_at: Instant::now(),
        show_hud,
        flash,
        overlay: None,
        cpu_ms: Samples::with_capacity(1 << 16),
        present_ms: Samples::with_capacity(1 << 16),
        last_present: None,
        present_ms_last: None,
        started: Instant::now(),
        error: None,
        captured: false,
    };
    event_loop.run_app(&mut app)?;
    let fmt = |name: &str, s: &mut Samples| match s.summary() {
        Some(x) => println!(
            "{name:<18} n {:>6}  p50 {:>7.3} ms  p99 {:>7.3} ms  max {:>7.3} ms  (dropped {})",
            x.n,
            x.p50,
            x.p99,
            x.max,
            s.dropped()
        ),
        None => println!("{name:<18} no samples"),
    };
    if let Some(g) = &app.gpu {
        println!(
            "adapter {} | {:?} | {}x{} | msaa {} | shadows {}",
            g.adapter_info.name,
            g.config.present_mode,
            g.config.width,
            g.config.height,
            app.args.msaa,
            !app.args.no_shadows
        );
    }
    fmt("cpu frame", &mut app.cpu_ms);
    fmt("present interval", &mut app.present_ms);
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

/// The keys `window_event` matches, as named in [`glass_window::console::KEYS`]. Keep it beside
/// the match: adding a key there without a help line fails the test below.
#[cfg(test)]
const HANDLED_KEYS: &[&str] = &[
    "M", "R", "C", "H", "S", "[ ]", ", .", "1 2", "P", "Tab", "F", "Esc",
];

#[cfg(test)]
mod tests {
    #[test]
    fn every_handled_key_is_in_the_help() {
        let help: Vec<&str> = glass_window::console::KEYS.iter().map(|k| k.0).collect();
        for k in super::HANDLED_KEYS {
            assert!(
                help.contains(k),
                "{k} is handled but missing from console::KEYS"
            );
        }
    }
}
