//! CPU scheduling helpers for the hot path (Plan 05).
//!
//! - [`set_uclamp_min`]: a per-thread utilization clamp floor (`sched_setattr` with
//!   `SCHED_FLAG_UTIL_CLAMP_MIN`). Under schedutil, a clamped thread makes the cluster run at the
//!   matching frequency while it is runnable, instead of starting each 30 fps frame at the idle
//!   clock. Unprivileged, inherited by threads and children created afterwards.
//! - [`perf_cpus`]: the CPUs with the highest capacity (the P-cores on a big.LITTLE part).
//! - [`pin_plan`], [`ort_affinity`], [`pin_current_thread`]: one P-core per landmark-run thread
//!   (Plan 05 T12). ORT runs each parallel op over the calling thread plus its pool workers; when
//!   the kernel wakes two of them on the same core, that op takes ~2.2× as long (Plan 05 T4).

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

/// One CPU per run thread: the calling (main) thread gets `perf[0]`, the `threads − 1` pool
/// workers get the next ones, as a bitmask for [`crate::backend::OrtOptions::worker_cpus`].
/// `None` when there are fewer perf CPUs than threads (or none: a symmetric machine), or a CPU
/// does not fit the 64-bit mask.
pub fn pin_plan(perf: &[usize], threads: usize) -> Option<(usize, u64)> {
    if threads == 0 || perf.len() < threads || perf[..threads].iter().any(|&c| c >= 64) {
        return None;
    }
    let mask = perf[1..threads].iter().fold(0u64, |m, &c| m | 1 << c);
    Some((perf[0], mask))
}

/// ORT's `session.intra_op_thread_affinities` value for a worker mask: one `;`-separated entry per
/// worker, ascending CPU order. ORT numbers logical processors from `base` (its config-key docs
/// count from 1; Plan 05 T12 checks the result in `/proc/<pid>/task/*/status`).
pub fn ort_affinity(mask: u64, base: usize) -> String {
    mask_cpus(mask)
        .into_iter()
        .map(|c| (c + base).to_string())
        .collect::<Vec<_>>()
        .join(";")
}

/// The CPUs set in a [`pin_plan`] mask, ascending.
pub fn mask_cpus(mask: u64) -> Vec<usize> {
    (0..64).filter(|c| mask >> c & 1 == 1).collect()
}

/// Restricts the **calling thread** to `cpu`. Threads it spawns afterwards inherit that, so call
/// it after the pools and helper threads exist.
pub fn pin_current_thread(cpu: usize) -> io::Result<()> {
    imp::pin_current_thread(cpu)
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

    pub(super) fn pin_current_thread(cpu: usize) -> io::Result<()> {
        // SAFETY: `cpu_set_t` is plain bits; all-zero is the empty set.
        let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        if cpu >= 8 * size_of::<libc::cpu_set_t>() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("cpu {cpu} out of range"),
            ));
        }
        // SAFETY: `cpu` is inside the set (checked above), so the bit write stays in bounds.
        unsafe { libc::CPU_SET(cpu, &mut set) };
        // SAFETY: pid 0 is the calling thread; `set` is a valid `cpu_set_t` of the size passed.
        let r = unsafe { libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &raw const set) };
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

    pub(super) fn pin_current_thread(_cpu: usize) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "thread pinning is Linux-only here",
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
    fn sched_pin_plan_and_ort_affinity() {
        // M2: P-cores 4–7, 4 threads → main on 4, workers on 5, 6, 7.
        let (main, mask) = pin_plan(&[4, 5, 6, 7], 4).unwrap();
        assert_eq!((main, mask), (4, 0b1110_0000));
        assert_eq!(ort_affinity(mask, 1), "6;7;8");
        assert_eq!(ort_affinity(mask, 0), "5;6;7");
        assert_eq!(mask_cpus(mask), vec![5, 6, 7]);
        assert_eq!(pin_plan(&[4, 5, 6, 7], 3), Some((4, 0b0110_0000)));
        assert_eq!(pin_plan(&[4, 5, 6, 7], 1), Some((4, 0))); // no workers
        assert_eq!(ort_affinity(0, 1), "");
        assert_eq!(pin_plan(&[4, 5, 6, 7], 5), None); // more threads than P-cores
        assert_eq!(pin_plan(&[], 4), None); // symmetric machine
        assert_eq!(pin_plan(&[4, 5, 6, 7], 0), None);
        assert_eq!(pin_plan(&[62, 63, 64], 3), None); // does not fit the mask
    }

    /// Runs on a fresh thread so the pin does not leak into other tests.
    #[cfg(target_os = "linux")]
    #[test]
    fn sched_pin_current_thread() {
        std::thread::spawn(|| {
            pin_current_thread(0).expect("unprivileged sched_setaffinity");
            let s = std::fs::read_to_string("/proc/thread-self/status").unwrap();
            let l = s
                .lines()
                .find(|l| l.starts_with("Cpus_allowed_list:"))
                .unwrap();
            assert_eq!(l.split_whitespace().nth(1), Some("0"));
            assert!(pin_current_thread(1 << 20).is_err());
        })
        .join()
        .unwrap();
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
            // Kernels built without CONFIG_UCLAMP_TASK (cosmo, 2026-12-17) answer EOPNOTSUPP.
            if let Err(e) = set_uclamp_min(0)
                && e.kind() == io::ErrorKind::Unsupported
            {
                eprintln!("skipped: kernel has no uclamp support ({e})");
                return;
            }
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
