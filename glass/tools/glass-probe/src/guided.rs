//! `--prompts turns` (Plan 13): a recording the person paces. Each action is read aloud; nothing is
//! recorded until they press Enter; a beep says the action is over and they can look back.
//!
//! The actions make the person look away from the screen, so nothing here depends on reading it.
//! Camera frames keep being dequeued while waiting (and are dropped), so the clip holds only the
//! takes: move ([`MOVE_S`]) → hold → beep → return ([`RETURN_S`]). A take that lost a frame is
//! repeated, never written.

use std::io::{BufRead as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use glass_capture::{Capture, Mode, RecWriter};

/// Time to get into the pose after Enter, and to come back after the beep (s).
pub const MOVE_S: f64 = 1.5;
pub const RETURN_S: f64 = 1.5;
/// Cue labels of those two parts; a `move` line also marks the start of a take.
const MOVE: &str = "move";
const RETURN: &str = "return";

#[derive(Debug)]
pub struct Action {
    pub cue: &'static str,
    /// Read aloud and printed.
    pub say: &'static str,
    pub hold_s: f64,
}

const fn act(cue: &'static str, say: &'static str, hold_s: f64) -> Action {
    Action { cue, say, hold_s }
}

pub const TURNS: [Action; 10] = [
    act("centre", "Look straight at the screen and hold still.", 3.0),
    act("turn-left", "Turn your head to your left, and hold.", 3.0),
    act("turn-right", "Turn your head to your right, and hold.", 3.0),
    act("nod-up", "Tip your head back, and hold.", 3.0),
    act("nod-down", "Put your chin down, and hold.", 3.0),
    act(
        "eyes-left",
        "Keep your head still. Move only your eyes to your left, and hold.",
        3.0,
    ),
    act(
        "eyes-right",
        "Keep your head still. Move only your eyes to your right, and hold.",
        3.0,
    ),
    act("centre", "Look straight at the screen and hold still.", 3.0),
    act(
        "shake",
        "Keep turning your head left and right until the beep.",
        5.0,
    ),
    act("centre", "Look straight at the screen and hold still.", 3.0),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Wait,
    /// Recording since this frame time (ns).
    Take(u64),
}

/// What the recorder does with one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    /// Waiting for Enter: drop the frame.
    Drop,
    /// Record it under this cue. `beep`: the action ended with this frame.
    Record { cue: &'static str, beep: bool },
    /// The take is over (frame not recorded): call [`Guide::finish_take`].
    TakeOver,
}

/// The sequence as a state machine over frame timestamps (no camera, sound or keyboard in it).
#[derive(Debug)]
pub struct Guide<'a> {
    actions: &'a [Action],
    step: usize,
    phase: Phase,
    beeped: bool,
}

impl<'a> Guide<'a> {
    pub fn new(actions: &'a [Action]) -> Self {
        Self {
            actions,
            step: 0,
            phase: Phase::Wait,
            beeped: false,
        }
    }

    /// The action to do now; `None` = all done.
    pub fn action(&self) -> Option<&'a Action> {
        self.actions.get(self.step)
    }

    pub fn waiting(&self) -> bool {
        self.phase == Phase::Wait
    }

    /// Feed a frame. `enter` = Enter was pressed since the last one (ignored during a take).
    pub fn frame(&mut self, t_ns: u64, enter: bool) -> Verdict {
        let Some(a) = self.action() else {
            return Verdict::Drop;
        };
        if self.phase == Phase::Wait {
            if !enter {
                return Verdict::Drop;
            }
            self.phase = Phase::Take(t_ns);
            self.beeped = false;
        }
        let Phase::Take(t0) = self.phase else {
            return Verdict::Drop;
        };
        let t = t_ns.saturating_sub(t0) as f64 * 1e-9;
        let hold_end = MOVE_S + a.hold_s;
        if t < MOVE_S {
            Verdict::Record {
                cue: MOVE,
                beep: false,
            }
        } else if t < hold_end {
            Verdict::Record {
                cue: a.cue,
                beep: false,
            }
        } else if t < hold_end + RETURN_S {
            Verdict::Record {
                cue: RETURN,
                beep: !std::mem::replace(&mut self.beeped, true),
            }
        } else {
            Verdict::TakeOver
        }
    }

    /// Back to waiting: on the next action if the take was good, else on the same one again.
    pub fn finish_take(&mut self, good: bool) {
        self.phase = Phase::Wait;
        self.step += good as usize;
    }
}

/// Where `tools/make_voice.py` puts the rendered phrases (relative to the working directory).
const VOICE_DIR: &str = "models/voice";
const ALL_DONE: &str = "All done. Thank you.";

fn phrase(a: &Action, again: bool) -> String {
    let pre = if again { "Again please. " } else { "" };
    format!("{pre}{} Press enter when ready.", a.say)
}

/// File name (no extension) of a phrase's rendering: its words joined by `-`. A reworded phrase gets
/// a new name, so a stale rendering is never played.
fn phrase_name(text: &str) -> String {
    let words: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    words.join("-")
}

/// Everything [`record`] may say for `actions`, as `(name, text)`, without repeats.
pub fn phrases(actions: &[Action]) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    let texts = actions
        .iter()
        .flat_map(|a| [phrase(a, false), phrase(a, true)])
        .chain([ALL_DONE.to_string()]);
    for t in texts {
        if v.iter().all(|(_, x)| *x != t) {
            v.push((phrase_name(&t), t));
        }
    }
    v
}

/// Speech and beep through external players, never blocking the camera loop.
#[derive(Debug)]
struct Voice {
    speech: Option<Child>,
    beeps: Vec<Child>,
    beep_wav: Vec<u8>,
}

/// 0.35 s, 880 Hz, mono 16-bit WAV with short fades (no clicks).
fn beep_wav() -> Vec<u8> {
    const RATE: u32 = 48_000;
    let n = RATE * 35 / 100;
    let bytes = n * 2;
    let mut w = Vec::with_capacity(44 + bytes as usize);
    w.extend(b"RIFF");
    w.extend((36 + bytes).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes()); // PCM
    w.extend(1u16.to_le_bytes()); // mono
    w.extend(RATE.to_le_bytes());
    w.extend((RATE * 2).to_le_bytes());
    w.extend(2u16.to_le_bytes());
    w.extend(16u16.to_le_bytes());
    w.extend(b"data");
    w.extend(bytes.to_le_bytes());
    for i in 0..n {
        let t = i as f64 / RATE as f64;
        let fade = (i.min(n - 1 - i) as f64 / 480.0).min(1.0);
        let v = (t * 880.0 * std::f64::consts::TAU).sin() * fade * 0.6;
        w.extend(((v * i16::MAX as f64) as i16).to_le_bytes());
    }
    w
}

impl Voice {
    fn new() -> Self {
        Self {
            speech: None,
            beeps: Vec::new(),
            beep_wav: beep_wav(),
        }
    }

    fn hush(&mut self) {
        if let Some(mut c) = self.speech.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn say(&mut self, text: &str) {
        self.hush();
        let wav = Path::new(VOICE_DIR).join(format!("{}.wav", phrase_name(text)));
        let mut cmd = if wav.is_file() {
            let mut c = Command::new("aplay");
            c.arg("-q").arg(&wav);
            c
        } else {
            let mut c = Command::new("espeak-ng");
            c.args(["-s", "150", "--", text]);
            c
        };
        self.speech = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();
        if self.speech.is_none() {
            eprintln!("    (no speech: aplay / espeak-ng not found, read the line above)");
        }
    }

    fn beep(&mut self) {
        self.hush();
        self.beeps
            .retain_mut(|c| !matches!(c.try_wait(), Ok(Some(_))));
        let child = Command::new("aplay")
            .args(["-q", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(mut c) => {
                // 34 KB fits the 64 KB pipe buffer, so this does not wait for the sound.
                if let Some(mut i) = c.stdin.take() {
                    let _ = i.write_all(&self.beep_wav);
                }
                self.beeps.push(c);
            }
            Err(_) => eprint!("\x07"),
        }
    }

    /// Let the last words out before exiting.
    fn finish(mut self) {
        for mut c in self.speech.take().into_iter().chain(self.beeps.drain(..)) {
            let _ = c.wait();
        }
    }
}

/// One message per Enter; the channel closes when stdin does.
fn enter_keys() -> Receiver<()> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            if line.is_err() || tx.send(()).is_err() {
                break;
            }
        }
    });
    rx
}

pub fn cues_path(clip: &Path) -> PathBuf {
    PathBuf::from(format!("{}.cues", clip.display()))
}

/// Run `actions` and write the clip and its `.cues`. `warmup` frames go by first (auto-exposure).
pub fn record(
    cap: &mut Capture,
    mode: &Mode,
    out: &Path,
    warmup: u32,
    actions: &[Action],
) -> Result<()> {
    if &mode.fourcc != b"NV12" {
        bail!("--record needs an NV12 mode, negotiated {mode}");
    }
    let mut w = RecWriter::create(
        out,
        mode.width,
        mode.height,
        (mode.fps() * 1000.0).round() as u32,
    )
    .with_context(|| format!("create {}", out.display()))?;
    for _ in 0..warmup {
        cap.next_newest(Duration::from_secs(2))?;
    }
    let keys = enter_keys();
    let mut voice = Voice::new();
    let mut guide = Guide::new(actions);
    let frame_len = (mode.width * mode.height * 3 / 2) as usize;
    let mut packed = Vec::with_capacity(frame_len);
    // The current take: frames, cue changes (index within the take), continuity.
    let mut take: Vec<u8> = Vec::new();
    let mut take_cues: Vec<(u32, &'static str)> = Vec::new();
    let mut last_seq: Option<u32> = None;
    let mut lost = 0u32;
    let mut cues: Vec<(u32, &'static str)> = Vec::new();
    let mut written = 0u32;

    let announce = |voice: &mut Voice, guide: &Guide<'_>, again: bool| {
        if let Some(a) = guide.action() {
            let text = phrase(a, again);
            eprintln!("\n[{}/{}] {text}", guide.step + 1, actions.len());
            voice.say(&text);
        }
    };
    eprintln!("Each action is read aloud. Press Enter, do it, and hold until the BEEP.");
    eprintln!(
        "Then look back at the screen; the next one waits for your Enter. Keep your body still."
    );
    announce(&mut voice, &guide, false);

    while guide.action().is_some() {
        let f = cap.next_newest(Duration::from_secs(2))?;
        let mut enter = false;
        loop {
            match keys.try_recv() {
                Ok(()) => enter = true,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    bail!("stdin closed: run this in a terminal (it waits for Enter)")
                }
            }
        }
        let was_waiting = guide.waiting();
        match guide.frame(f.t_ns, enter) {
            Verdict::Drop => {}
            Verdict::Record { cue, beep } => {
                if was_waiting {
                    voice.hush();
                    eprintln!("    go: hold until the beep");
                    take.clear();
                    take_cues.clear();
                    last_seq = None;
                    lost = 0;
                }
                if beep {
                    voice.beep();
                    eprintln!("    BEEP: done, look back at the screen");
                }
                if let Some(s) = last_seq {
                    lost += f.sequence.wrapping_sub(s).saturating_sub(1);
                }
                last_seq = Some(f.sequence);
                if take_cues.last().map(|c| c.1) != Some(cue) {
                    take_cues.push(((take.len() / frame_len) as u32, cue));
                }
                let uv = f.uv.context("NV12 frame without a chroma plane")?;
                crate::pack_nv12(
                    f.y,
                    uv,
                    f.stride as usize,
                    f.width as usize,
                    f.height as usize,
                    &mut packed,
                );
                take.extend_from_slice(&packed);
            }
            Verdict::TakeOver => {
                let good = lost == 0;
                if good {
                    for frame in take.chunks_exact(frame_len) {
                        w.push(frame)?;
                    }
                    cues.extend(take_cues.iter().map(|&(i, c)| (written + i, c)));
                    written += (take.len() / frame_len) as u32;
                } else {
                    eprintln!("    the camera lost {lost} frame(s): this one is repeated");
                }
                guide.finish_take(good);
                announce(&mut voice, &guide, !good);
            }
        }
    }
    let h = w
        .finish()
        .with_context(|| format!("finish {}", out.display()))?;
    let text: String = cues.iter().map(|(i, c)| format!("{i} {c}\n")).collect();
    let cp = cues_path(out);
    crate::write_bytes(&cp, text.as_bytes())?;
    voice.say(ALL_DONE);
    println!(
        "\nALL DONE\nrecording:  {} ({} frames, {}x{}, {} bytes)\ncues:       {} ({} lines)",
        out.display(),
        h.frames,
        h.width,
        h.height,
        h.file_len(),
        cp.display(),
        cues.len()
    );
    voice.finish();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn rec(cue: &'static str, beep: bool) -> Verdict {
        Verdict::Record { cue, beep }
    }

    #[test]
    fn guide_waits_for_enter_and_beeps_once() {
        let a = [act("a", "", 3.0), act("b", "", 1.0)];
        let mut g = Guide::new(&a);
        for s in 0..600 {
            assert_eq!(
                g.frame(s * 1000 * MS, false),
                Verdict::Drop,
                "never starts alone"
            );
        }
        let t0 = 600_000 * MS;
        assert_eq!(g.frame(t0, true), rec("move", false));
        assert_eq!(
            g.frame(t0 + 1400 * MS, true),
            rec("move", false),
            "Enter mid-take"
        );
        assert_eq!(g.frame(t0 + 1500 * MS, false), rec("a", false));
        assert_eq!(g.frame(t0 + 4499 * MS, false), rec("a", false));
        assert_eq!(
            g.frame(t0 + 4500 * MS, false),
            rec("return", true),
            "beep at the end"
        );
        assert_eq!(
            g.frame(t0 + 4600 * MS, false),
            rec("return", false),
            "only once"
        );
        assert_eq!(g.frame(t0 + 6000 * MS, false), Verdict::TakeOver);
        g.finish_take(false);
        assert_eq!(g.action().unwrap().cue, "a", "a bad take is repeated");
        g.finish_take(true);
        assert_eq!(g.action().unwrap().cue, "b");
        assert_eq!(g.frame(t0 + 9000 * MS, false), Verdict::Drop, "waits again");
        assert_eq!(g.frame(t0 + 9100 * MS, true), rec("move", false));
        assert_eq!(
            g.frame(t0 + 11_600 * MS, false),
            rec("return", true),
            "beeps again"
        );
        g.finish_take(true);
        assert!(g.action().is_none());
    }

    #[test]
    fn phrases_have_unique_safe_names() {
        let p = phrases(&TURNS);
        assert_eq!(
            p.len(),
            17,
            "8 distinct actions, each also as a repeat, + all done"
        );
        for (i, (name, text)) in p.iter().enumerate() {
            assert!(name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
            assert!(name.len() < 200 && !text.contains('\t'));
            assert!(p[..i].iter().all(|(n, _)| n != name), "{name} twice");
        }
    }

    #[test]
    fn beep_is_a_valid_wav_that_fits_a_pipe() {
        let w = beep_wav();
        assert_eq!((&w[..4], &w[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
        let data = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
        assert_eq!(w.len(), 44 + data);
        assert!(w.len() < 65_536, "{}", w.len());
    }
}
