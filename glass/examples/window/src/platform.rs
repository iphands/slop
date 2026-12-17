//! Pick the windowing backend: Wayland whenever a compositor answers, X11 only as the fallback.
//!
//! winit alone picks Wayland only when `WAYLAND_DISPLAY` (or `WAYLAND_SOCKET`) is set, else X11 via
//! `DISPLAY` (`winit-0.30.13/src/platform_impl/linux/mod.rs:734`), and wayland-client cannot connect
//! without `WAYLAND_DISPLAY` (`wayland-client-0.31.15/src/conn.rs:69`). A shell that predates the
//! Wayland session (a stale tmux pane) therefore ran glass-window under XWayland: scaled pixels
//! and a `Suboptimal` surface on every resize (Plan 03, 2026-12-17). So we look for the compositor
//! socket ourselves and only fall back when none answers.

use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

/// What to run on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backend {
    /// Wayland. `adopt = Some(name)`: `WAYLAND_DISPLAY` was missing; set it to `name` first.
    Wayland { adopt: Option<String> },
    /// X11, with the reason Wayland was not used.
    X11 { reason: String },
}

/// Wayland compositor sockets (`wayland-N`, not `*.lock`) in `runtime_dir`, sorted.
pub fn wayland_sockets(runtime_dir: &Path) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(runtime_dir) else {
        return Vec::new();
    };
    let mut out: Vec<String> = dir
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_socket()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("wayland-") && !n.ends_with(".lock"))
        .collect();
    out.sort();
    out
}

/// The socket path `WAYLAND_DISPLAY` names: absolute as given, else under `XDG_RUNTIME_DIR`
/// (libwayland's rule).
pub fn socket_path(display: &str, runtime_dir: Option<&Path>) -> Option<PathBuf> {
    let p = Path::new(display);
    if p.is_absolute() {
        Some(p.to_path_buf())
    } else {
        runtime_dir.map(|d| d.join(p))
    }
}

fn answers(path: &Path) -> bool {
    UnixStream::connect(path).is_ok()
}

/// Decide the backend from the environment. Probes candidate sockets with a connect (opened and
/// closed at once).
pub fn choose(
    force_x11: bool,
    wayland_display: Option<&str>,
    wayland_socket_set: bool,
    runtime_dir: Option<&Path>,
) -> Backend {
    if force_x11 {
        return Backend::X11 {
            reason: "--x11 given".into(),
        };
    }
    if wayland_socket_set {
        return Backend::Wayland { adopt: None }; // an inherited fd: trust it
    }
    if let Some(d) = wayland_display.filter(|d| !d.is_empty()) {
        return match socket_path(d, runtime_dir) {
            Some(p) if answers(&p) => Backend::Wayland { adopt: None },
            Some(p) => Backend::X11 {
                reason: format!("WAYLAND_DISPLAY={d}, but {} does not answer", p.display()),
            },
            None => Backend::X11 {
                reason: format!("WAYLAND_DISPLAY={d}, but XDG_RUNTIME_DIR is not set"),
            },
        };
    }
    let Some(dir) = runtime_dir else {
        return Backend::X11 {
            reason: "WAYLAND_DISPLAY and XDG_RUNTIME_DIR are not set".into(),
        };
    };
    match wayland_sockets(dir)
        .into_iter()
        .find(|s| answers(&dir.join(s)))
    {
        Some(s) => Backend::Wayland { adopt: Some(s) },
        None => Backend::X11 {
            reason: format!("no Wayland compositor answers in {}", dir.display()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glass-platform-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn platform_prefers_a_live_compositor_and_falls_back_with_a_reason() {
        let dir = scratch("choose");
        // A dead socket (bound, then the listener dropped) sorts first; the live one must win.
        drop(UnixListener::bind(dir.join("wayland-0")).unwrap());
        let _live = UnixListener::bind(dir.join("wayland-1")).unwrap();
        std::fs::write(dir.join("wayland-1.lock"), b"").unwrap();
        std::fs::write(dir.join("wayland-9"), b"not a socket").unwrap();
        assert_eq!(wayland_sockets(&dir), vec!["wayland-0", "wayland-1"]);

        let adopt = |s: &str| Backend::Wayland {
            adopt: Some(s.into()),
        };
        // Unset (or empty) WAYLAND_DISPLAY: adopt the live socket.
        assert_eq!(choose(false, None, false, Some(&dir)), adopt("wayland-1"));
        assert_eq!(
            choose(false, Some(""), false, Some(&dir)),
            adopt("wayland-1")
        );
        // Set and live: use it as is.
        let ok = Backend::Wayland { adopt: None };
        assert_eq!(choose(false, Some("wayland-1"), false, Some(&dir)), ok);
        let abs = dir.join("wayland-1");
        assert_eq!(choose(false, abs.to_str(), false, None), ok);
        // Set but dead, forced, or nothing to find: X11 with a reason.
        let x11 = |b: Backend| matches!(b, Backend::X11 { .. });
        assert!(x11(choose(false, Some("wayland-0"), false, Some(&dir))));
        assert!(x11(choose(true, Some("wayland-1"), false, Some(&dir))));
        assert!(x11(choose(false, None, false, None)));
        assert!(x11(choose(false, None, false, Some(&dir.join("missing")))));
        // An inherited WAYLAND_SOCKET fd is trusted.
        assert_eq!(choose(false, None, true, None), ok);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
