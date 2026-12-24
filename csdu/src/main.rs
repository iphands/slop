//! `du -xh --max-depth=1 | sort -h`, but with the space files really take up on btrfs.

mod btrfs;
mod human;
mod scan;
mod tally;

use clap::Parser;
use human::human;
use scan::{Backend, Kernel, Options};
use std::io::{self, BufWriter, IsTerminal, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tally::{Entry, Size};

/// Disk usage per directory with true btrfs sizes: compressed, and shared data counted once.
///
/// Like `du -xh --max-depth=1 | sort -h`, with two sizes per row: the space really used on
/// disk, then the full size that du itself would report. In the first, data shared by several rows (reflinks, hardlinks,
/// snapshots) is counted in the first of them in path order, so rows add up to the total.
/// Must be run as root: the kernel shows extent sizes to nobody else.
#[derive(Parser, Debug)]
#[command(version)]
struct Cli {
    /// Directories or files to measure
    #[arg(value_name = "PATH", default_value = ".")]
    paths: Vec<PathBuf>,

    /// How many levels of directories to list; 0 lists only each PATH
    #[arg(short = 'd', long, value_name = "N", default_value_t = 1)]
    max_depth: usize,

    /// List files too, not just directories
    #[arg(short, long)]
    all: bool,

    /// Print exact byte counts
    #[arg(short, long)]
    bytes: bool,

    /// Largest first
    #[arg(short, long)]
    reverse: bool,

    /// Also show how well the data on disk is compressed: its uncompressed size, and the ratio
    #[arg(short, long)]
    compression: bool,

    /// Descend into other filesystems and subvolumes. Files that are not on btrfs are
    /// counted by allocated blocks, and rows that include any are marked
    #[arg(long)]
    cross: bool,

    /// Write pending data to disk first; without this, very recent writes are not counted
    #[arg(long)]
    sync: bool,
}

impl Cli {
    /// Padding that keeps tab-separated sizes aligned; not wanted by scripts.
    fn width(&self) -> usize {
        match (io::stdout().is_terminal(), self.bytes) {
            (false, _) => 0,
            (true, true) => 15,
            (true, false) => 6,
        }
    }
}

/// Drop paths that lie inside another given path: their data would be counted there already.
fn drop_nested(paths: Vec<PathBuf>, cross: bool) -> Vec<PathBuf> {
    let known: Vec<_> = paths
        .iter()
        .map(|p| Some((p.canonicalize().ok()?, p.metadata().ok()?.dev())))
        .collect();
    let mut kept = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let outer = known[i].as_ref().and_then(|(me, my_dev)| {
            (0..paths.len()).find(|&j| {
                known[j].as_ref().is_some_and(|(other, dev)| {
                    // Of two spellings of the same path, keep the first.
                    j != i
                        && me.starts_with(other)
                        && (me != other || j < i)
                        && (cross || dev == my_dev)
                })
            })
        });
        match outer {
            Some(j) => eprintln!(
                "csdu: skipping {}: already part of {}",
                path.display(),
                paths[j].display()
            ),
            None => kept.push(path.clone()),
        }
    }
    kept
}

/// Check that a path can be measured at all, before walking for minutes.
fn check(path: &Path, cli: &Cli) -> Result<(), String> {
    let show = |e: io::Error| format!("{}: {e}", path.display());
    if Kernel.btrfs_id(path).map_err(show)?.is_none() {
        if cli.cross {
            return Ok(());
        }
        return Err(format!(
            "{}: not on btrfs (use --cross to count allocated blocks instead)",
            path.display()
        ));
    }
    let file = scan::open(path, 0).map_err(show)?;
    let ino = file.metadata().map_err(show)?.ino();
    match Kernel.extents(&file, ino, &mut |_| {}) {
        Err(e) if e.raw_os_error() == Some(libc::EPERM) => {
            Err("must be run as root: btrfs only shows compressed sizes to CAP_SYS_ADMIN".into())
        }
        other => other.map_err(show),
    }
}

fn sync(path: &Path) -> io::Result<()> {
    let file = scan::open(path, 0)?;
    // SAFETY: plain system call on an open descriptor.
    match unsafe { libc::syncfs(file.as_raw_fd()) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Smallest first, each PATH after its contents when sizes tie, and the only PATH always last.
fn sort(entries: &mut [Entry]) {
    let single = entries.iter().filter(|e| e.is_root).count() == 1;
    // Entries arrive with parents before children; reversing makes the stable sort put
    // children first among equals.
    entries.reverse();
    entries.sort_by_key(|e| (single && e.is_root, e.size.disk));
}

fn write_row(
    out: &mut impl Write,
    path: &[u8],
    size: Size,
    boundary: bool,
    cli: &Cli,
    w: usize,
) -> io::Result<()> {
    let show = |n: u64| if cli.bytes { n.to_string() } else { human(n) };
    write!(out, "{:<w$}\t{:<w$}\t", show(size.disk), show(size.du))?;
    if cli.compression {
        let ratio = match size.raw {
            0 => "-".into(),
            raw => format!(
                "{}%",
                (u128::from(size.disk) * 100 + u128::from(raw) / 2) / u128::from(raw)
            ),
        };
        write!(out, "{:<w$}\t{ratio}\t", show(size.raw))?;
    }
    out.write_all(path)?;
    out.write_all(if boundary {
        b"\t(not scanned; use --cross)\n"
    } else if size.skipped {
        b"\t(parts not scanned; use --cross)\n"
    } else if size.estimated {
        b"\t(includes non-btrfs files)\n"
    } else {
        b"\n"
    })
}

fn write_all(mut entries: Vec<Entry>, cli: &Cli) -> io::Result<()> {
    let mut total = Size::default();
    let mut roots = 0;
    for e in entries.iter().filter(|e| e.is_root) {
        total.add(e.size);
        roots += 1;
    }
    sort(&mut entries);
    let mut rows: Vec<(&[u8], Size, bool)> = entries
        .iter()
        .map(|e| (e.path.as_os_str().as_bytes(), e.size, e.boundary))
        .collect();
    if roots > 1 {
        rows.push((b"total", total, false));
    }
    if cli.reverse {
        rows.reverse();
    }

    let mut out = BufWriter::new(io::stdout().lock());
    // Only for people: scripts and `sort -h` get nothing but rows.
    let w = cli.width();
    if w > 0 {
        write!(out, "{:<w$}\t{:<w$}\t", "DISK", "DU")?;
        if cli.compression {
            write!(out, "{:<w$}\tRATIO\t", "UNCOMP")?;
        }
        writeln!(out, "PATH")?;
    }
    for (path, size, boundary) in rows {
        write_row(&mut out, path, size, boundary, cli, w)?;
    }
    out.flush()
}

fn main() -> ExitCode {
    let mut cli = Cli::parse();
    let mut failed = false;
    let paths = drop_nested(std::mem::take(&mut cli.paths), cli.cross);
    let paths: Vec<PathBuf> = paths
        .into_iter()
        .filter(|p| {
            let sync = if cli.sync {
                sync(p).map_err(|e| format!("{}: {e}", p.display()))
            } else {
                Ok(())
            };
            match sync.and_then(|()| check(p, &cli)) {
                Ok(()) => true,
                Err(e) => {
                    eprintln!("csdu: {e}");
                    failed = true;
                    false
                }
            }
        })
        .collect();
    if paths.is_empty() {
        return ExitCode::from(2);
    }

    let opts = Options {
        max_depth: cli.max_depth,
        all: cli.all,
        cross: cli.cross,
    };
    let found = scan::scan(&Kernel, &paths, opts);
    failed |= found.had_errors;
    let entries = tally::tally(found.rows, found.chunks, &found.estimated);
    match write_all(entries, &cli) {
        // `csdu | head` is not a failure.
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => {
            eprintln!("csdu: writing output: {e}");
            ExitCode::FAILURE
        }
        _ if failed => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, is_root: bool, disk: u64) -> Entry {
        Entry {
            path: path.into(),
            is_root,
            boundary: false,
            size: Size {
                disk,
                raw: disk,
                du: disk,
                ..Size::default()
            },
        }
    }

    fn sorted(mut e: Vec<Entry>) -> Vec<String> {
        sort(&mut e);
        e.into_iter()
            .map(|e| e.path.display().to_string())
            .collect()
    }

    #[test]
    fn arguments_are_consistent() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
        let c = Cli::parse_from(["csdu", "-d2", "-abrc", "x", "y"]);
        assert!(
            c.max_depth == 2
                && c.all
                && c.bytes
                && c.reverse
                && c.compression
                && c.paths.len() == 2
        );
        let c = Cli::parse_from(["csdu"]);
        assert!(c.max_depth == 1 && !c.cross && c.paths == [PathBuf::from(".")]);
    }

    #[test]
    fn smallest_first_and_total_last() {
        let e = vec![
            entry(".", true, 9),
            entry("./a", false, 5),
            entry("./b", false, 4),
        ];
        assert_eq!(sorted(e), ["./b", "./a", "."]);
        // The total stays last even when one child holds everything.
        let e = vec![
            entry(".", true, 9),
            entry("./a", false, 9),
            entry("./b", false, 0),
        ];
        assert_eq!(sorted(e), ["./b", "./a", "."]);
    }

    #[test]
    fn several_roots_sort_by_size() {
        let e = vec![
            entry("x", true, 9),
            entry("x/a", false, 1),
            entry("y", true, 3),
        ];
        assert_eq!(sorted(e), ["x/a", "y", "x"]);
    }

    #[test]
    fn boundary_rows_are_marked_and_beat_estimated() {
        let size = |estimated| Size {
            estimated,
            ..Size::default()
        };
        let mut out = Vec::new();
        let cli = Cli::parse_from(["csdu", "-b"]);
        write_row(&mut out, b"./sub", size(false), true, &cli, 0).unwrap();
        assert_eq!(out, b"0\t0\t./sub\t(not scanned; use --cross)\n");
        out.clear();
        // A boundary row has no chunks, so it can never be estimated,
        // but the marker must win if both flags were ever set.
        write_row(&mut out, b"./mnt", size(true), true, &cli, 0).unwrap();
        assert_eq!(out, b"0\t0\t./mnt\t(not scanned; use --cross)\n");
        out.clear();
        write_row(&mut out, b"./a", size(true), false, &cli, 0).unwrap();
        assert_eq!(out, b"0\t0\t./a\t(includes non-btrfs files)\n");
        out.clear();
        let partial = Size {
            skipped: true,
            ..Size::default()
        };
        write_row(&mut out, b"./var", partial, false, &cli, 0).unwrap();
        assert_eq!(out, b"0\t0\t./var\t(parts not scanned; use --cross)\n");
    }

    #[test]
    fn nested_and_repeated_paths_are_dropped() {
        let t = tempfile::tempdir().unwrap();
        let (a, ab, abc) = (
            t.path().join("a"),
            t.path().join("ab"),
            t.path().join("a/c"),
        );
        std::fs::create_dir_all(&abc).unwrap();
        std::fs::create_dir(&ab).unwrap();
        let kept = drop_nested(vec![abc, a.clone(), a.join("."), ab.clone()], false);
        assert_eq!(kept, [a, ab]);
    }
}
