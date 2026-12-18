//! Where the eye comes from each frame: the glass socket (with prediction) or the mouse.

use std::time::{Duration, Instant};

use crate::eye::{self, Recenter};
use crate::world::{DummyPose, PoseInput, TrackedHead, dummy_pose};
use glam::Vec3;
use glass_client::proto::limits;
use glass_client::{Control, Packet, Raw, Subscriber, flags, now_monotonic_ns, ops};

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

/// glassd's corrections, as it last reported them. They apply to every client of that glassd.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub turn_gain: f32,
    pub z_gain: f32,
    /// Metres.
    pub z_ref: f32,
}

#[derive(Debug)]
pub struct EyeSource {
    pub mode: Mode,
    sub: Option<Subscriber>,
    last_packet: Option<Packet>,
    /// The raw block that came with `last_packet`.
    last_raw_block: Option<Raw>,
    last_try: Option<Instant>,
    /// Last cursor position (physical px); `None` until the first move → eye straight ahead.
    pub cursor: Option<(f64, f64)>,
    pub mouse_z: f32,
    pub predict: bool,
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
    /// Where the tracker believes the user is (world view): the uncorrected pose, frozen on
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
    pub fn new(mode: Mode, predict: bool) -> Self {
        let mut s = Self {
            mode,
            sub: None,
            last_packet: None,
            last_raw_block: None,
            last_try: None,
            cursor: None,
            mouse_z: eye::Z_DEFAULT,
            predict,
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
                // For the settings and for where the head really is; per connection.
                if let Err(e) = sub.request_raw(true) {
                    tracing::warn!("could not ask glassd for the raw data: {e}");
                }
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

    /// `R`: the eye is straight ahead from now on (here only), and its distance becomes the one
    /// glassd's `z_gain` leaves alone (for every client).
    pub fn recenter(&mut self) {
        self.recenter.set(self.last_raw);
        tracing::info!(offset = %self.last_raw, "recentered");
        if self.settings().is_ok()
            && let Some(sub) = &self.sub
            && let Err(e) = sub.send_control(&Control::new(ops::Z_REF_HERE, 0.0))
        {
            tracing::warn!("could not set the distance reference: {e}");
        }
    }

    /// The raw block of the newest packet, if glassd sends it.
    pub fn raw(&self) -> Option<&Raw> {
        self.sub.as_ref().and(self.last_raw_block.as_ref())
    }

    /// The corrections in force, or why they are not known.
    pub fn settings(&self) -> Result<Settings, &'static str> {
        if let Some(r) = self.raw() {
            return Ok(Settings {
                turn_gain: r.turn_gain,
                z_gain: r.z_gain,
                z_ref: r.z_ref,
            });
        }
        Err(match (&self.sub, &self.last_packet) {
            (None, _) => "no glassd running",
            (_, Some(p)) if p.version < 2 => "this glassd is too old: rebuild and restart it",
            _ => "no data from glassd yet",
        })
    }

    /// `,` / `.`: step glassd's turn gain; returns the new value.
    pub fn step_turn_gain(&mut self, steps: f32) -> Result<f32, String> {
        let g = eye::step_gain(self.settings()?.turn_gain, steps, limits::TURN_GAIN);
        self.send(ops::TURN_GAIN, g, |r| &mut r.turn_gain)
    }

    /// `[` / `]`: step glassd's distance gain; returns the new value.
    pub fn step_z_gain(&mut self, steps: f32) -> Result<f32, String> {
        let g = eye::step_gain(self.settings()?.z_gain, steps, limits::Z_GAIN);
        self.send(ops::Z_GAIN, g, |r| &mut r.z_gain)
    }

    fn send(&mut self, op: u16, v: f32, field: fn(&mut Raw) -> &mut f32) -> Result<f32, String> {
        let sub = self.sub.as_ref().ok_or("no glassd running")?;
        sub.send_control(&Control::new(op, v))
            .map_err(|e| format!("glassd did not take it: {e}"))?;
        // Until the next packet reports it: a second key press steps on from here.
        if let Some(r) = &mut self.last_raw_block {
            *field(r) = v;
        }
        Ok(v)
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
                let got = sub.latest_full();
                let t1 = now_monotonic_ns();
                read_ns = Some(t1.saturating_sub(t0));
                match got {
                    Ok(Some((p, raw))) => {
                        packet = Some(PacketTiming {
                            cap_to_pub_ns: p.t_publish_ns.saturating_sub(p.t_capture_ns),
                            pub_to_read_ns: t1.saturating_sub(p.t_publish_ns),
                            cam_fps: p.cam_fps_milli as f32 / 1000.0,
                        });
                        self.last_packet = Some(p);
                        self.last_raw_block = raw;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        tracing::warn!("glassd went away: {e}");
                        self.sub = None;
                        self.last_packet = None;
                        self.last_raw_block = None;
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
                        // The uncorrected eyes: where they really are.
                        eyes: p.has(flags::EYES).then(|| {
                            self.last_raw_block
                                .map_or((p.eye_l, p.eye_r), |r| (r.smooth_eye_l, r.smooth_eye_r))
                        }),
                    })
                } else {
                    PoseInput::Hold
                });
                let (raw, source) = if !p.has(flags::FACE) {
                    (self.last_raw, Source::GlassNoFace)
                } else if eye::is_stale(now, p.t_capture_ns) {
                    (self.last_raw, Source::GlassStale)
                } else {
                    let v = if self.predict {
                        p.predict_viewpoint(now + present_delay_ns)
                    } else {
                        p.viewpoint
                    };
                    (Vec3::from(v), Source::Glass)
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

#[cfg(test)]
mod tests {
    use super::*;
    use glass_client::proto::Full;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixDatagram;

    /// An eye source on one end of a socket pair; the test plays glassd on the other.
    fn connected() -> (EyeSource, UnixDatagram) {
        let (ours, glassd) = UnixDatagram::pair().unwrap();
        glassd.set_nonblocking(true).unwrap();
        let mut s = EyeSource::new(Mode::Mouse, false);
        s.mode = Mode::Auto;
        s.sub = Some(Subscriber::from_fd(OwnedFd::from(ours)));
        (s, glassd)
    }

    fn full() -> Full {
        let mut f = Full::default();
        f.packet.flags = flags::FACE | flags::EYES;
        f.packet.t_capture_ns = now_monotonic_ns();
        f.packet.viewpoint = [0.01, 0.02, 0.6];
        f.packet.eye_l = [-0.02, 0.02, 0.6];
        f.packet.eye_r = [0.04, 0.02, 0.6];
        f.raw.smooth_eye_l = [0.03, 0.02, 0.6];
        f.raw.smooth_eye_r = [0.09, 0.02, 0.6];
        (f.raw.turn_gain, f.raw.z_gain, f.raw.z_ref) = (0.4, 1.0, 0.6);
        f
    }

    fn sent(glassd: &UnixDatagram) -> Vec<(u16, f32)> {
        let mut buf = [0u8; 64];
        std::iter::from_fn(|| glassd.recv(&mut buf).ok().map(|n| buf[..n].to_vec()))
            .map(|b| Control::decode(&b).unwrap())
            .map(|c| (c.op, c.value))
            .collect()
    }

    #[test]
    fn input_renders_the_corrected_eye_and_draws_the_true_ones() {
        let (mut s, glassd) = connected();
        glassd.send(full().as_bytes()).unwrap();
        let out = s.sample((1, 1), 0);
        assert_eq!(out.source, Source::Glass);
        assert_eq!(
            out.eye,
            Vec3::new(0.01, 0.02, 0.6),
            "as sent: nothing added here"
        );
        assert_eq!(out.pose.eye_l, Vec3::new(0.03, 0.02, 0.6));
        // Without the raw block the packet's eyes have to do.
        glassd.send(&full().packet.encode()).unwrap();
        assert_eq!(s.sample((1, 1), 0).pose.eye_l, Vec3::new(-0.02, 0.02, 0.6));
    }

    #[test]
    fn input_gain_keys_step_what_glassd_reports() {
        let (mut s, glassd) = connected();
        assert!(s.step_turn_gain(1.0).is_err(), "nothing known yet");
        glassd.send(full().as_bytes()).unwrap();
        s.sample((1, 1), 0);
        // Two presses before the next packet: the second steps on from the first.
        assert!((s.step_turn_gain(1.0).unwrap() - 0.5).abs() < 1e-6);
        assert!((s.step_turn_gain(1.0).unwrap() - 0.6).abs() < 1e-6);
        assert!((s.step_z_gain(-1.0).unwrap() - 0.9).abs() < 1e-6);
        s.recenter();
        let got = sent(&glassd);
        let ops: Vec<u16> = got.iter().map(|c| c.0).collect();
        assert_eq!(
            ops,
            [ops::TURN_GAIN, ops::TURN_GAIN, ops::Z_GAIN, ops::Z_REF_HERE]
        );
        assert!((got[1].1 - 0.6).abs() < 1e-6);
        // The next packet is the truth again, whoever changed it.
        glassd.send(full().as_bytes()).unwrap();
        s.sample((1, 1), 0);
        assert_eq!(s.settings().unwrap().turn_gain, 0.4);
    }

    #[test]
    fn input_says_why_the_gains_are_unknown() {
        let (mut s, glassd) = connected();
        let mut old = full().packet;
        old.version = 1;
        glassd.send(&old.encode()).unwrap();
        assert_eq!(s.sample((1, 1), 0).source, Source::Glass, "still usable");
        assert!(s.settings().unwrap_err().contains("too old"));
        s.recenter();
        assert_eq!(
            sent(&glassd),
            [],
            "nothing is sent to one that cannot read it"
        );
        s.sub = None;
        assert!(s.settings().unwrap_err().contains("no glassd"));
    }
}
