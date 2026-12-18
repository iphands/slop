//! Where the eye comes from each frame: the glass socket (with prediction) or the mouse.

use std::time::{Duration, Instant};

use crate::eye::{self, Recenter, SwingTrack, TurnGain};
use crate::world::{DummyPose, PoseInput, TrackedHead, dummy_pose};
use glam::{Quat, Vec3};
use glass_client::proto::MAX_PREDICT_S;
use glass_client::{Packet, Subscriber, flags, now_monotonic_ns};

const RECONNECT_EVERY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Use the tracker when it is running, else the mouse; keep trying to connect.
    Auto,
    /// Mouse only (toggled with `M`).
    Mouse,
}

/// What produced this frame's eye (for the HUD).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Glass,
    GlassStale,
    GlassNoFace,
    Mouse,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Glass => "glass",
            Source::GlassStale => "glass (stale)",
            Source::GlassNoFace => "glass (no face)",
            Source::Mouse => "mouse",
        }
    }
}

#[derive(Debug)]
pub struct EyeSource {
    pub mode: Mode,
    sub: Option<Subscriber>,
    last_packet: Option<Packet>,
    last_try: Option<Instant>,
    /// Last cursor position (physical px); `None` until the first move → eye straight ahead.
    pub cursor: Option<(f64, f64)>,
    pub mouse_z: f32,
    pub predict: bool,
    /// Damps eye motion from head turns (tracked eyes only).
    pub turn: TurnGain,
    swing: SwingTrack,
    recenter: Recenter,
    last_raw: Vec3,
    last_pose: Option<DummyPose>,
}

/// Timings carried by (or measured on) the newest packet, on the frame it was read (for the HUD).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PacketTiming {
    /// `t_publish − t_capture`: glassd's whole pipeline, driver delay included.
    pub cap_to_pub_ns: u64,
    /// Read time − `t_publish`: how long the packet waited in the socket.
    pub pub_to_read_ns: u64,
    /// glassd's camera rate (`cam_fps_milli` / 1000).
    pub cam_fps: f32,
}

/// One frame's answer.
#[derive(Clone, Copy, Debug)]
pub struct EyeSample {
    pub eye: Vec3,
    pub source: Source,
    /// now − t_capture of the pose used, if any.
    pub pose_age_ns: Option<u64>,
    /// Where the tracker believes the user is (world view): raw packet pose, frozen on
    /// no-face/stale, or a dummy facing the screen at the render eye.
    pub pose: DummyPose,
    /// Time spent draining + decoding the socket this frame (`None` = not connected).
    pub read_ns: Option<u64>,
    /// `seq` of the packet the eye came from.
    pub seq: Option<u64>,
    /// Set on the frames where a new packet arrived.
    pub packet: Option<PacketTiming>,
}

impl EyeSource {
    pub fn new(mode: Mode, predict: bool, turn: TurnGain) -> Self {
        let mut s = Self {
            mode,
            sub: None,
            last_packet: None,
            last_try: None,
            cursor: None,
            mouse_z: eye::Z_DEFAULT,
            predict,
            turn,
            swing: SwingTrack::default(),
            recenter: Recenter::default(),
            last_raw: Vec3::new(0.0, 0.0, eye::Z_DEFAULT),
            last_pose: None,
        };
        s.try_connect();
        s
    }

    fn try_connect(&mut self) {
        self.last_try = Some(Instant::now());
        match Subscriber::connect_default() {
            Ok(sub) => {
                tracing::info!("connected to glassd");
                self.sub = Some(sub);
            }
            Err(e) => tracing::debug!("glassd not available: {e}"),
        }
    }

    pub fn toggle_mouse(&mut self) {
        self.mode = match self.mode {
            Mode::Auto => Mode::Mouse,
            Mode::Mouse => Mode::Auto,
        };
        tracing::info!(mode = ?self.mode, "eye source mode");
    }

    /// The last eye before recentering, turn gain applied (`R` takes its distance as the z-gain reference).
    pub fn last_raw(&self) -> Vec3 {
        self.last_raw
    }

    pub fn recenter(&mut self) {
        self.recenter.set(self.last_raw);
        tracing::info!(offset = %self.last_raw, "recentered");
    }

    /// The eye for a frame expected on screen `present_delay_ns` from now.
    pub fn sample(&mut self, window_size: (u32, u32), present_delay_ns: u64) -> EyeSample {
        let now = now_monotonic_ns();
        let mut out = None;
        let mut pose_in = None;
        let (mut read_ns, mut packet) = (None, None);
        if self.mode == Mode::Auto {
            if self.sub.is_none() && self.last_try.is_none_or(|t| t.elapsed() >= RECONNECT_EVERY) {
                self.try_connect();
            }
            if let Some(sub) = self.sub.as_mut() {
                let t0 = now_monotonic_ns();
                let got = sub.latest();
                let t1 = now_monotonic_ns();
                read_ns = Some(t1.saturating_sub(t0));
                match got {
                    Ok(Some(p)) => {
                        packet = Some(PacketTiming {
                            cap_to_pub_ns: p.t_publish_ns.saturating_sub(p.t_capture_ns),
                            pub_to_read_ns: t1.saturating_sub(p.t_publish_ns),
                            cam_fps: p.cam_fps_milli as f32 / 1000.0,
                        });
                        if p.has(flags::FACE) {
                            let q = Quat::from_array(p.head_quat).normalize();
                            self.swing.push(p.t_capture_ns, self.turn.swing(q));
                        } else {
                            self.swing.reset();
                        }
                        self.last_packet = Some(p);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        tracing::warn!("glassd went away: {e}");
                        self.sub = None;
                        self.last_packet = None;
                        self.swing.reset();
                        read_ns = None;
                    }
                }
            }
            if self.sub.is_some()
                && let Some(p) = &self.last_packet
            {
                let age = now.saturating_sub(p.t_capture_ns);
                let fresh = p.has(flags::FACE) && !eye::is_stale(now, p.t_capture_ns);
                pose_in = Some(if fresh {
                    PoseInput::Tracked(TrackedHead {
                        head_pos: p.head_pos,
                        head_quat: p.head_quat,
                        eyes: p.has(flags::EYES).then_some((p.eye_l, p.eye_r)),
                    })
                } else {
                    PoseInput::Hold
                });
                let (raw, source) = if !p.has(flags::FACE) {
                    (self.last_raw, Source::GlassNoFace)
                } else if eye::is_stale(now, p.t_capture_ns) {
                    (self.last_raw, Source::GlassStale)
                } else {
                    let (v, dt) = if self.predict {
                        let target = now + present_delay_ns;
                        // The same span `predict_viewpoint` extrapolates over.
                        let dt = target.saturating_sub(p.t_capture_ns) as f32 * 1e-9;
                        (p.predict_viewpoint(target), dt.min(MAX_PREDICT_S))
                    } else {
                        (p.viewpoint, 0.0)
                    };
                    let v = Vec3::from(v);
                    (self.turn.apply(v, self.swing.at(dt)), Source::Glass)
                };
                out = Some((raw, source, Some(age)));
            }
        }
        let (raw, source, pose_age_ns) = out.unwrap_or_else(|| {
            (
                eye::mouse_eye(
                    self.cursor
                        .unwrap_or((window_size.0 as f64 / 2.0, window_size.1 as f64 / 2.0)),
                    window_size,
                    self.mouse_z,
                ),
                Source::Mouse,
                None,
            )
        });
        self.last_raw = raw;
        let eye = self.recenter.apply(raw);
        let pose = dummy_pose(pose_in.unwrap_or(PoseInput::Eye(eye)), self.last_pose);
        self.last_pose = Some(pose);
        EyeSample {
            eye,
            source,
            pose_age_ns,
            pose,
            read_ns,
            seq: pose_age_ns.and(self.last_packet.as_ref()).map(|p| p.seq),
            packet,
        }
    }
}
