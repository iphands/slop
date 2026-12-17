//! CPU scheduling helpers for the hot path (Plan 05).
//!
//! - [`set_uclamp_min`]: a per-thread utilization clamp floor (`sched_setattr` with
//!   `SCHED_FLAG_UTIL_CLAMP_MIN`). Under schedutil, a clamped thread makes the cluster run at the
//!   matching frequency while it is runnable, instead of starting each 30 fps frame at the idle
//!   clock. Unprivileged, inherited by threads and children created afterwards.
//! - [`perf_cpus`]: the CPUs with the highest capacity (the P-cores on a big.LITTLE part).

use std::io;
use std::path::Path;

/// Highest value `uclamp.min` accepts (`SCHED_CAPACITY_SCALE`).
pub const UCLAMP_MAX: u32 = 1024;

/// Sets `uclamp.min` of the **calling thread** to `value` (0..=1024), keeping its policy and
/// priority. Threads spawned afterwards inherit the clamp, so call this before creating a pool.
pub fn set_uclamp_min(value: u32) -> io::Result<()> {
    if value > UCLAMP_MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("uclamp.min {value} > {UCLAMP_MAX}"),
        ));
    }
    imp::set_uclamp_min(value)
}

/// The calling thread's `(uclamp.min, effective uclamp.min)` as the kernel reports them in
/// `/proc/thread-self/sched`. The effective value is what a cgroup clamp leaves of the request.
pub fn uclamp_min() -> io::Result<(u32, u32)> {
    let text = std::fs::read_to_string("/proc/thread-self/sched")?;
    parse_uclamp_min(&text).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "no uclamp.min in /proc/thread-self/sched (kernel without CONFIG_UCLAMP_TASK?)",
        )
    })
}

/// The CPUs with the maximum `cpu_capacity` (fallback: maximum `cpufreq/cpuinfo_max_freq`), in
/// ascending order. Empty when sysfs has neither, or every CPU is the same (no point pinning).
pub fn perf_cpus() -> Vec<usize> {
    perf_cpus_in(Path::new("/sys/devices/system/cpu"))
}

fn perf_cpus_in(root: &Path) -> Vec<usize> {
    for leaf in ["cpu_capacity", "cpufreq/cpuinfo_max_freq"] {
        let mut v: Vec<(usize, u64)> = cpu_dirs(root)
            .into_iter()
            .filter_map(|(n, dir)| {
                let s = std::fs::read_to_string(dir.join(leaf)).ok()?;
                Some((n, s.trim().parse().ok()?))
            })
            .collect();
        if v.is_empty() {
            continue;
        }
        v.sort_unstable();
        let max = v.iter().map(|&(_, c)| c).max().unwrap_or(0);
        if v.iter().all(|&(_, c)| c == max) {
            return Vec::new();
        }
        return v
            .into_iter()
            .filter(|&(_, c)| c == max)
            .map(|(n, _)| n)
            .collect();
    }
    Vec::new()
}

fn cpu_dirs(root: &Path) -> Vec<(usize, std::path::PathBuf)> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    rd.filter_map(|e| {
        let e = e.ok()?;
        let n = e.file_name().to_str()?.strip_prefix("cpu")?.parse().ok()?;
        Some((n, e.path()))
    })
    .collect()
}

fn parse_uclamp_min(text: &str) -> Option<(u32, u32)> {
    let field = |name: &str| {
        text.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim() == name).then(|| v.trim().parse().ok())?
        })
    };
    Some((field("uclamp.min")?, field("effective uclamp.min")?))
}

#[cfg(target_os = "linux")]
mod imp {
    use std::io;

    /// `struct sched_attr` as of Linux 5.3 (`SCHED_ATTR_SIZE_VER1`). `libc::sched_attr` is the
    /// 48-byte VER0 layout, which has no utilization-clamp fields.
    #[repr(C)]
    #[derive(Debug, Default)]
    struct SchedAttr {
        size: u32,
        sched_policy: u32,
        sched_flags: u64,
        sched_nice: i32,
        sched_priority: u32,
        sched_runtime: u64,
        sched_deadline: u64,
        sched_period: u64,
        sched_util_min: u32,
        sched_util_max: u32,
    }
    const _: () = assert!(size_of::<SchedAttr>() == 56);
    const _: () = assert!(std::mem::offset_of!(SchedAttr, sched_util_min) == 48);

    pub(super) fn set_uclamp_min(value: u32) -> io::Result<()> {
        let attr = SchedAttr {
            size: size_of::<SchedAttr>() as u32,
            sched_flags: (libc::SCHED_FLAG_KEEP_POLICY
                | libc::SCHED_FLAG_KEEP_PARAMS
                | libc::SCHED_FLAG_UTIL_CLAMP_MIN) as u64,
            sched_util_min: value,
            ..Default::default()
        };
        // SAFETY: `attr` is a valid, initialised VER1 `sched_attr` that outlives the call; pid 0 is
        // the calling thread; flags 0. The kernel only reads `size` bytes from the pointer.
        let r = unsafe {
            libc::syscall(
                libc::SYS_sched_setattr,
                0 as libc::pid_t,
                &raw const attr,
                0 as libc::c_uint,
            )
        };
        if r == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use std::io;

    pub(super) fn set_uclamp_min(_value: u32) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "uclamp is Linux-only",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_sysfs(cpus: &[(usize, Option<u64>, Option<u64>)]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "glass-sched-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        for &(n, cap, freq) in cpus {
            let d = root.join(format!("cpu{n}"));
            std::fs::create_dir_all(d.join("cpufreq")).unwrap();
            if let Some(c) = cap {
                std::fs::write(d.join("cpu_capacity"), format!("{c}\n")).unwrap();
            }
            if let Some(f) = freq {
                std::fs::write(d.join("cpufreq/cpuinfo_max_freq"), format!("{f}\n")).unwrap();
            }
        }
        // Noise that must be ignored.
        std::fs::create_dir_all(root.join("cpufreq")).unwrap();
        std::fs::create_dir_all(root.join("cpuidle")).unwrap();
        std::fs::write(root.join("online"), "0-7\n").unwrap();
        root
    }

    #[test]
    fn sched_perf_cpus_by_capacity() {
        let caps = [571, 571, 571, 571, 1024, 1024, 1024, 1024];
        let cpus: Vec<_> = (0..8).map(|n| (n, Some(caps[n]), Some(1))).collect();
        let root = fake_sysfs(&cpus);
        assert_eq!(perf_cpus_in(&root), vec![4, 5, 6, 7]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sched_perf_cpus_falls_back_to_max_freq() {
        let cpus: Vec<_> = (0..12)
            .map(|n| (n, None, Some(if n >= 10 { 3_204_000 } else { 2_424_000 })))
            .collect();
        let root = fake_sysfs(&cpus);
        assert_eq!(perf_cpus_in(&root), vec![10, 11]); // numeric order, not "cpu10" < "cpu2"
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sched_perf_cpus_empty_when_symmetric_or_missing() {
        let root = fake_sysfs(&[(0, Some(1024), None), (1, Some(1024), None)]);
        assert!(perf_cpus_in(&root).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
        assert!(perf_cpus_in(Path::new("/nonexistent/glass")).is_empty());
    }

    #[test]
    fn sched_parse_proc_sched() {
        let text = "se.vruntime                                  :          1.000000\n\
                    uclamp.min                                   :                  768\n\
                    uclamp.max                                   :                 1024\n\
                    effective uclamp.min                         :                  512\n\
                    effective uclamp.max                         :                 1024\n";
        assert_eq!(parse_uclamp_min(text), Some((768, 512)));
        assert_eq!(parse_uclamp_min("se.vruntime : 1\n"), None);
    }

    #[test]
    fn sched_rejects_out_of_range() {
        assert_eq!(
            set_uclamp_min(1025).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    /// Runs on a fresh thread so the clamp does not leak into other tests' threads.
    #[cfg(target_os = "linux")]
    #[test]
    fn sched_uclamp_round_trip() {
        std::thread::spawn(|| {
            for v in [256, 0] {
                set_uclamp_min(v).expect("unprivileged sched_setattr(UTIL_CLAMP_MIN)");
                let (req, _eff) = uclamp_min().unwrap();
                assert_eq!(req, v);
            }
            // A thread spawned now inherits the calling thread's clamp.
            set_uclamp_min(300).unwrap();
            let child = std::thread::spawn(|| uclamp_min().unwrap().0)
                .join()
                .unwrap();
            assert_eq!(child, 300);
        })
        .join()
        .unwrap();
    }
}
