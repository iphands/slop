//! Parallel directory walk that collects a `Chunk` for everything stored on disk.

use crate::btrfs::{self, Extent, SearchBuf};
use crate::tally::{Chunk, Chunks, Row};
use rayon::Scope;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirEntryExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

/// The kernel calls the scan depends on, replaceable in tests.
pub trait Backend: Sync {
    /// The UUID of the btrfs filesystem holding `path`, or `None` if it is another kind.
    fn btrfs_id(&self, path: &Path) -> io::Result<Option<[u8; 16]>>;
    /// Whether a directory found on btrfs only marks where a nested subvolume was when a snapshot
    /// was taken. Snapshots don't include those: the directory is empty, and refuses ioctls.
    fn is_stub(&self, path: &Path, ino: u64) -> io::Result<bool>;
    fn extents(&self, file: &File, ino: u64, f: &mut dyn FnMut(Extent)) -> io::Result<()>;
}

fn on_btrfs(path: &Path) -> io::Result<bool> {
    let c = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: statfs is plain old data, `c` is NUL-terminated, and both outlive the call.
    let magic = unsafe {
        let mut st: libc::statfs = std::mem::zeroed();
        if libc::statfs(c.as_ptr(), &mut st) != 0 {
            return Err(io::Error::last_os_error());
        }
        st.f_type
    };
    Ok(magic == libc::BTRFS_SUPER_MAGIC)
}

pub struct Kernel;

impl Backend for Kernel {
    fn btrfs_id(&self, path: &Path) -> io::Result<Option<[u8; 16]>> {
        if !on_btrfs(path)? {
            return Ok(None);
        }
        btrfs::fsid(&open(path, 0)?).map(Some)
    }

    fn is_stub(&self, path: &Path, ino: u64) -> io::Result<bool> {
        // BTRFS_EMPTY_SUBVOL_DIR_OBJECTID. But a mounted ext4 has a root inode 2 as well.
        Ok(ino == 2 && on_btrfs(path)?)
    }

    fn extents(&self, file: &File, ino: u64, f: &mut dyn FnMut(Extent)) -> io::Result<()> {
        thread_local!(static BUF: RefCell<SearchBuf> = RefCell::default());
        BUF.with_borrow_mut(|buf| btrfs::extents(file, ino, buf, f))
    }
}

/// Never blocks on a FIFO or takes a terminal, in case a file is swapped under us.
pub fn open(path: &Path, extra: i32) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY | extra)
        .open(path)
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub max_depth: usize,
    pub all: bool,
    pub cross: bool,
}

/// One device number, as chunk namespaces.
#[derive(Clone, Copy, Debug)]
struct Dev {
    dev: u64,
    /// For data identified by inode.
    inodes: u32,
    /// For data identified by disk address; shared by all subvolumes. `None`: not btrfs.
    extents: Option<u32>,
}

#[derive(Default)]
struct Spaces {
    next: u32,
    devs: HashMap<u64, Dev>,
    btrfs: HashMap<[u8; 16], u32>,
    estimated: HashSet<u32>,
}

impl Spaces {
    fn alloc(&mut self) -> u32 {
        self.next += 1;
        self.next
    }
}

pub struct Found {
    pub rows: Vec<Row>,
    pub chunks: Chunks,
    /// Chunk namespaces whose sizes are `st_blocks`, not real on-disk sizes.
    pub estimated: HashSet<u32>,
    pub had_errors: bool,
}

struct Scanner<'a, B> {
    backend: &'a B,
    opts: Options,
    rows: RwLock<Vec<Row>>,
    spaces: Mutex<Spaces>,
    chunks: Chunks,
    had_errors: AtomicBool,
}

/// Where a directory's contents get counted.
#[derive(Clone, Copy)]
struct Place {
    root: usize,
    row: u32,
    depth: usize,
    dev: Dev,
}

/// What reading one directory has turned up so far.
#[derive(Default)]
struct Batch {
    /// The directory's own chunk. Files that have no other links and no row of their own are added
    /// to it, since they can only be found again together with it. This saves a chunk per file.
    dir: Option<Chunk>,
    /// Whether `dir` holds anything.
    used: bool,
    chunks: Vec<Chunk>,
}

impl Batch {
    /// Add a file's own chunk. `alone`: it has no other links, and isn't a mount point.
    fn push(&mut self, c: Chunk, alone: bool) {
        match &mut self.dir {
            Some(d) if alone && (d.space, d.row) == (c.space, c.row) => {
                d.disk += c.disk;
                d.raw += c.raw;
                d.du += c.du;
                self.used = true;
            }
            _ => self.chunks.push(c),
        }
    }
}

/// Scan `roots`. A symlink given as a root is followed; no others are.
pub fn scan<B: Backend>(backend: &B, roots: &[PathBuf], opts: Options) -> Found {
    let s = Scanner {
        backend,
        opts,
        rows: RwLock::default(),
        spaces: Mutex::default(),
        chunks: Chunks::default(),
        had_errors: AtomicBool::new(false),
    };
    rayon::scope(|scope| {
        for (i, path) in roots.iter().enumerate() {
            if let Err(e) = s.root(scope, i, path) {
                s.warn(path, &e);
            }
        }
    });
    Found {
        rows: s.rows.into_inner().unwrap(),
        chunks: s.chunks,
        estimated: s.spaces.into_inner().unwrap().estimated,
        had_errors: s.had_errors.into_inner(),
    }
}

/// Whether descending into a directory crosses a filesystem or subvolume
/// boundary. A mount point changes `st_dev`. A nested subvolume does not
/// change `st_dev`, but its root carries inode 256
/// (BTRFS_FIRST_FREE_OBJECTID) — a heuristic, since objectids are
/// recycled, so only apply it when the parent device is btrfs, where
/// 256 is an ordinary inode number on every other filesystem. `--cross`
/// crosses both.
fn is_boundary(child: &Metadata, parent: &Dev, cross: bool) -> bool {
    crosses(
        child.ino(),
        child.dev() != parent.dev,
        parent.extents.is_some(),
        cross,
    )
}

/// Pure form of `is_boundary`, so the inode-256 guard is reachable in tests.
fn crosses(ino: u64, dev_changed: bool, parent_is_btrfs: bool, cross: bool) -> bool {
    !cross && (dev_changed || (parent_is_btrfs && ino == 256))
}

impl<B: Backend> Scanner<'_, B> {
    fn warn(&self, path: &Path, e: &io::Error) {
        self.had_errors.store(true, Ordering::Relaxed);
        eprintln!("csdu: {}: {e}", path.display());
    }

    fn add_row(&self, root: usize, parent: Option<u32>, path: &Path, boundary: bool) -> u32 {
        let mut rows = self.rows.write().unwrap();
        rows.push(Row {
            root,
            parent,
            path: path.to_owned(),
            boundary,
            skipped: false,
        });
        rows.len() as u32 - 1
    }

    /// Note that something inside a row is left out.
    fn mark_skipped(&self, row: u32) {
        self.rows.write().unwrap()[row as usize].skipped = true;
    }

    fn finish(&self, batch: Batch) {
        let dir = batch.dir.filter(|_| batch.used);
        self.chunks
            .add(batch.chunks.into_iter().chain(dir), |a, b| {
                let rows = self.rows.read().unwrap();
                rows[a as usize].order(&rows[b as usize]).is_lt()
            });
    }

    fn dev(&self, path: &Path, dev: u64) -> io::Result<Dev> {
        let mut s = self.spaces.lock().unwrap();
        if let Some(&d) = s.devs.get(&dev) {
            return Ok(d);
        }
        let id = self.backend.btrfs_id(path)?;
        let inodes = s.alloc();
        let extents = match id {
            Some(id) => Some(match s.btrfs.get(&id) {
                Some(&space) => space,
                None => {
                    let space = s.alloc();
                    s.btrfs.insert(id, space);
                    space
                }
            }),
            None => {
                s.estimated.insert(inodes);
                None
            }
        };
        let d = Dev {
            dev,
            inodes,
            extents,
        };
        s.devs.insert(dev, d);
        Ok(d)
    }

    fn root<'s>(&'s self, scope: &Scope<'s>, root: usize, path: &Path) -> io::Result<()> {
        let meta = path.metadata()?;
        let dev = self.dev(path, meta.dev())?;
        let row = self.add_row(root, None, path, false);
        let place = Place {
            root,
            row,
            depth: 0,
            dev,
        };
        if meta.is_dir() {
            let path = path.to_owned();
            scope.spawn(move |scope| self.dir(scope, &path, place));
        } else if meta.is_file() {
            let mut batch = Batch::default();
            self.file(path, None, place, &mut batch)?;
            self.finish(batch);
        }
        Ok(())
    }

    fn dir<'s>(&'s self, scope: &Scope<'s>, path: &Path, place: Place) {
        let entries = match path.read_dir() {
            Ok(e) => e,
            Err(e) => return self.warn(path, &e),
        };
        let mut batch = Batch::default();
        match path.metadata() {
            Ok(meta) if meta.dev() == place.dev.dev => {
                batch.dir = Some(chunk(&meta, place));
                batch.used = meta.blocks() > 0;
            }
            Ok(_) => {}
            Err(e) => self.warn(path, &e),
        }
        for entry in entries {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    self.warn(path, &e);
                    break;
                }
            };
            let child = entry.path();
            let result = entry.file_type().and_then(|t| {
                if t.is_dir() {
                    self.subdir(scope, child.clone(), &entry.metadata()?, place)
                } else if t.is_file() {
                    self.file(&child, Some(entry.ino()), place, &mut batch)
                } else {
                    batch.chunks.extend(node(&entry.metadata()?, place));
                    Ok(())
                }
            });
            if let Err(e) = result {
                self.warn(&child, &e);
            }
        }
        self.finish(batch);
    }

    fn subdir<'s>(
        &'s self,
        scope: &Scope<'s>,
        path: PathBuf,
        meta: &Metadata,
        parent: Place,
    ) -> io::Result<()> {
        let mut place = Place {
            depth: parent.depth + 1,
            ..parent
        };
        let listed = place.depth <= self.opts.max_depth;
        if parent.dev.extents.is_some() && self.backend.is_stub(&path, meta.ino())? {
            if listed {
                self.add_row(parent.root, Some(parent.row), &path, false);
            }
            return Ok(());
        }
        if is_boundary(meta, &parent.dev, self.opts.cross) {
            // List it, as du -x does for a mount point, but do not descend.
            if listed {
                self.add_row(parent.root, Some(parent.row), &path, true);
            } else {
                self.mark_skipped(parent.row);
            }
            return Ok(());
        }
        if meta.dev() != parent.dev.dev {
            place.dev = self.dev(&path, meta.dev())?;
        }
        if listed {
            place.row = self.add_row(parent.root, Some(parent.row), &path, false);
        }
        scope.spawn(move |scope| self.dir(scope, &path, place));
        Ok(())
    }

    /// `entry_ino` is the inode number in the directory entry, or `None` for a file named on the
    /// command line. Only those may be symlinks.
    fn file(
        &self,
        path: &Path,
        entry_ino: Option<u64>,
        place: Place,
        batch: &mut Batch,
    ) -> io::Result<()> {
        let flags = if entry_ino.is_some() {
            libc::O_NOFOLLOW
        } else {
            0
        };
        // Opening is only needed, and only known to be harmless, on btrfs.
        let (file, meta) = if place.dev.extents.is_some() {
            let file = open(path, flags)?;
            let meta = file.metadata()?;
            (Some(file), meta)
        } else if entry_ino.is_some() {
            (None, path.symlink_metadata()?)
        } else {
            (None, path.metadata()?)
        };
        if !meta.is_file() {
            return Ok(());
        }
        let mut dev = place.dev;
        if meta.dev() != dev.dev {
            // Another file bind-mounted over this one.
            if !self.opts.cross {
                self.mark_skipped(place.row);
                return Ok(());
            }
            dev = self.dev(path, meta.dev())?;
        }

        let mut row = place.row;
        if self.opts.all && entry_ino.is_some() && place.depth < self.opts.max_depth {
            row = self.add_row(place.root, Some(place.row), path, false);
        }
        let place = Place { row, dev, ..place };
        // With a file mounted over it, the entry still has the inode number of the one below.
        let alone = meta.nlink() == 1 && entry_ino == Some(meta.ino());
        batch.push(chunk(&meta, place), alone);
        let Some(space) = dev.extents else {
            return Ok(());
        };
        let file = match file {
            Some(f) => f,
            None => open(path, flags)?,
        };
        self.backend.extents(&file, meta.ino(), &mut |e| {
            batch.chunks.push(Chunk {
                space,
                id: e.id,
                row,
                disk: e.disk,
                raw: e.raw,
                du: 0,
            });
        })
    }
}

/// An inode's own chunk. On btrfs its on-disk size is 0, because its extents have their own chunks;
/// elsewhere allocated blocks are the best there is.
fn chunk(meta: &Metadata, place: Place) -> Chunk {
    let du = meta.blocks() * 512;
    let disk = if place.dev.extents.is_some() { 0 } else { du };
    Chunk {
        space: place.dev.inodes,
        id: meta.ino(),
        row: place.row,
        disk,
        raw: disk,
        du,
    }
}

/// The chunk of anything but a regular file, if it has blocks and is really on this device.
fn node(meta: &Metadata, place: Place) -> Option<Chunk> {
    (meta.blocks() > 0 && meta.dev() == place.dev.dev).then(|| chunk(meta, place))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tally::tally;
    use std::fs;
    use std::io::Read;

    /// Files contain their own extents: lines of `id disk`, with `-` for inline data that is not
    /// shared. A directory called `stub` is one.
    struct Fake;

    impl Backend for Fake {
        fn btrfs_id(&self, _: &Path) -> io::Result<Option<[u8; 16]>> {
            Ok(Some([1; 16]))
        }

        fn is_stub(&self, path: &Path, _: u64) -> io::Result<bool> {
            Ok(path.ends_with("stub"))
        }

        fn extents(&self, mut file: &File, ino: u64, f: &mut dyn FnMut(Extent)) -> io::Result<()> {
            let mut text = String::new();
            file.read_to_string(&mut text)?;
            for line in text.lines() {
                let (id, disk) = line.split_once(' ').ok_or(io::ErrorKind::InvalidData)?;
                let disk = disk.parse().unwrap();
                f(Extent {
                    id: id.parse().unwrap_or(u64::MAX - ino),
                    disk,
                    raw: disk,
                });
            }
            Ok(())
        }
    }

    struct NotBtrfs;

    impl Backend for NotBtrfs {
        fn btrfs_id(&self, _: &Path) -> io::Result<Option<[u8; 16]>> {
            Ok(None)
        }

        fn is_stub(&self, _: &Path, _: u64) -> io::Result<bool> {
            panic!("stubs are only looked for on btrfs")
        }

        fn extents(&self, _: &File, _: u64, _: &mut dyn FnMut(Extent)) -> io::Result<()> {
            panic!("tree search on a non-btrfs file")
        }
    }

    const D1: Options = Options {
        max_depth: 1,
        all: false,
        cross: false,
    };

    fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = t.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        t
    }

    /// `(path relative to the tree, disk size)` for each row, and whether anything failed.
    fn sizes(t: &tempfile::TempDir, opts: Options) -> (Vec<(String, u64)>, bool) {
        let f = scan(&Fake, &[t.path().to_owned()], opts);
        let rows = tally(f.rows, f.chunks, &f.estimated)
            .into_iter()
            .map(|e| {
                (
                    e.path.strip_prefix(t.path()).unwrap().display().to_string(),
                    e.size.disk,
                )
            })
            .collect();
        (rows, f.had_errors)
    }

    fn pairs(want: &[(&str, u64)]) -> Vec<(String, u64)> {
        want.iter().map(|(p, n)| (p.to_string(), *n)).collect()
    }

    #[test]
    fn deep_files_count_in_the_row_above_them() {
        let t = tree(&[
            ("loose", "1 1\n"),
            ("a/f", "2 10\n"),
            ("a/b/c/f", "3 100\n"),
            ("d/f", "4 1000\n"),
        ]);
        assert_eq!(
            sizes(&t, D1),
            (pairs(&[("", 1111), ("a", 110), ("d", 1000)]), false)
        );
        assert_eq!(
            sizes(&t, Options { max_depth: 0, ..D1 }).0,
            pairs(&[("", 1111)])
        );
        let deep = sizes(&t, Options { max_depth: 9, ..D1 }).0;
        assert_eq!(
            deep,
            pairs(&[
                ("", 1111),
                ("a", 110),
                ("a/b", 100),
                ("a/b/c", 100),
                ("d", 1000)
            ])
        );
    }

    #[test]
    fn all_lists_files_down_to_the_same_depth() {
        let t = tree(&[("loose", "1 1\n"), ("a/f", "2 10\n")]);
        let all = Options { all: true, ..D1 };
        assert_eq!(
            sizes(&t, all).0,
            pairs(&[("", 11), ("a", 10), ("loose", 1)])
        );
        let two = Options {
            max_depth: 2,
            ..all
        };
        assert_eq!(
            sizes(&t, two).0,
            pairs(&[("", 11), ("a", 10), ("a/f", 10), ("loose", 1)])
        );
    }

    #[test]
    fn shared_extents_and_hardlinks_count_once() {
        let t = tree(&[
            ("b/f", "7 100\n"),
            ("a/f", "7 100\n7 100\n8 5\n"),
            ("b/tiny", "- 3\n"),
        ]);
        fs::hard_link(t.path().join("b/tiny"), t.path().join("a/tiny")).unwrap();
        fs::hard_link(t.path().join("b/f"), t.path().join("b/f2")).unwrap();
        assert_eq!(sizes(&t, D1).0, pairs(&[("", 108), ("a", 108), ("b", 0)]));
    }

    #[test]
    fn separate_inline_files_both_count() {
        let t = tree(&[("a/x", "- 3\n"), ("a/y", "- 3\n")]);
        assert_eq!(sizes(&t, D1).0, pairs(&[("", 6), ("a", 6)]));
    }

    #[test]
    fn stubs_are_empty_directories_and_not_errors() {
        // A real one can't have contents; these show that it isn't opened.
        let t = tree(&[("a/stub/f", "nonsense"), ("stub/f", "nonsense")]);
        for cross in [false, true] {
            let opts = Options { cross, ..D1 };
            let want = pairs(&[("", 0), ("a", 0), ("stub", 0)]);
            assert_eq!(sizes(&t, opts), (want, false));
            let f = scan(&Fake, &[t.path().to_owned()], opts);
            assert!(f.rows.iter().all(|r| !r.boundary && !r.skipped));
        }
    }

    #[test]
    fn only_real_btrfs_stubs_have_inode_2() {
        // /proc's subdirectories aren't on btrfs, whatever their inode.
        assert!(!Kernel.is_stub(Path::new("/proc"), 2).unwrap());
        assert!(!Kernel.is_stub(Path::new("/nonexistent"), 256).unwrap());
    }

    #[test]
    fn unlisted_boundaries_mark_the_row_above_them() {
        // /dev/shm or /dev/pts is a mount point on any Linux system that has a /dev at all.
        let dev = Path::new("/dev").metadata().unwrap().dev();
        let mounted = ["/dev/shm", "/dev/pts"]
            .iter()
            .any(|p| Path::new(p).metadata().is_ok_and(|m| m.dev() != dev));
        assert!(mounted, "no mount point to test with");
        let entries = |max_depth| {
            let opts = Options { max_depth, ..D1 };
            let f = scan(&NotBtrfs, &["/dev".into()], opts);
            tally(f.rows, f.chunks, &f.estimated)
        };
        let top = entries(0);
        assert!(top.len() == 1 && top[0].size.skipped && !top[0].boundary);
        let listed = entries(1);
        assert!(listed[0].size.skipped && !listed[0].boundary);
        assert!(listed.iter().any(|e| e.boundary && e.size.skipped));
        assert!(listed.iter().any(|e| !e.size.skipped));
    }

    #[test]
    fn single_files_share_their_directory_s_chunk() {
        let c = |space, id, row| Chunk {
            space,
            id,
            row,
            disk: 0,
            raw: 0,
            du: 8,
        };
        let mut b = Batch {
            dir: Some(c(1, 256, 0)),
            ..Batch::default()
        };
        b.push(c(1, 300, 0), true);
        assert!(b.used && b.chunks.is_empty() && b.dir.unwrap().du == 16);
        // Not if it could turn up elsewhere, has its own row, or is on another device.
        b.push(c(1, 301, 0), false);
        b.push(c(1, 302, 1), true);
        b.push(c(2, 303, 0), true);
        assert!(b.chunks.len() == 3 && b.dir.unwrap().du == 16);
    }

    #[test]
    fn symlinks_and_special_files_are_ignored() {
        let t = tree(&[("a/f", "1 1\n")]);
        std::os::unix::fs::symlink("a", t.path().join("dirlink")).unwrap();
        std::os::unix::fs::symlink("a/f", t.path().join("link")).unwrap();
        let _sock = std::os::unix::net::UnixListener::bind(t.path().join("sock")).unwrap();
        assert_eq!(sizes(&t, D1), (pairs(&[("", 1), ("a", 1)]), false));
    }

    #[test]
    fn one_bad_file_is_reported_and_the_rest_counted() {
        let t = tree(&[("a/bad", "nonsense"), ("a/f", "1 1\n")]);
        assert_eq!(sizes(&t, D1), (pairs(&[("", 1), ("a", 1)]), true));
    }

    #[test]
    fn subvolume_root_is_a_boundary_only_on_btrfs_without_cross() {
        // Inode 256 on a btrfs parent, same device: a nested subvolume.
        assert!(crosses(256, false, true, false));
        // --cross crosses subvolumes too.
        assert!(!crosses(256, false, true, true));
        // Inode 256 on a non-btrfs parent is an ordinary directory.
        assert!(!crosses(256, false, false, false));
        // An ordinary inode on btrfs is not a boundary.
        assert!(!crosses(1138, false, true, false));
    }

    #[test]
    fn mount_points_are_boundaries_on_st_dev_alone() {
        // A changed st_dev is a boundary regardless of filesystem, and
        // --cross crosses it.
        assert!(crosses(1138, true, false, false));
        assert!(!crosses(1138, true, false, true));
        // A changed st_dev plus inode 256 is still a single boundary.
        assert!(crosses(256, true, true, false));
        assert!(!crosses(256, true, true, true));
    }

    #[test]
    fn is_boundary_wraps_crosses() {
        // The Metadata/Dev wrapper agrees with the pure predicate on a
        // real directory, whatever its inode happens to be.
        let t = tempfile::tempdir().unwrap();
        let meta = t.path().metadata().unwrap();
        let parent = Dev {
            dev: meta.dev(),
            inodes: 1,
            extents: Some(2),
        };
        assert_eq!(
            is_boundary(&meta, &parent, false),
            crosses(meta.ino(), false, true, false)
        );
        assert!(!is_boundary(&meta, &parent, true));
    }

    #[test]
    fn missing_root_is_an_error_without_a_row() {
        let f = scan(&Fake, &["/nonexistent/csdu".into()], D1);
        assert!(f.had_errors && f.rows.is_empty());
    }

    #[test]
    fn a_file_can_be_a_root() {
        let t = tree(&[("f", "1 9\n")]);
        for all in [false, true] {
            let f = scan(&Fake, &[t.path().join("f")], Options { all, ..D1 });
            let got = tally(f.rows, f.chunks, &f.estimated);
            assert_eq!((got.len(), got[0].size.disk), (1, 9));
        }
    }

    /// `du`'s own numbers for the rows it prints, in path order.
    fn real_du(path: &Path, depth: usize) -> Vec<(PathBuf, u64)> {
        let out = std::process::Command::new("du")
            .args(["-x", "-B1", &format!("--max-depth={depth}")])
            .arg(path)
            .output()
            .unwrap();
        let mut rows: Vec<_> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|l| l.split_once('\t').unwrap())
            .map(|(n, p)| (p.into(), n.parse().unwrap()))
            .collect();
        rows.sort();
        rows
    }

    fn du_column(backend: &impl Backend, path: &Path, max_depth: usize) -> Vec<(PathBuf, u64)> {
        let opts = Options { max_depth, ..D1 };
        let f = scan(backend, &[path.to_owned()], opts);
        tally(f.rows, f.chunks, &f.estimated)
            .into_iter()
            .map(|e| (e.path, e.size.du))
            .collect()
    }

    #[test]
    fn second_size_is_what_du_reports() {
        let big = "9 1\n".repeat(5000);
        let t = tree(&[
            ("loose", "- 1\n"),
            ("a/f", &big),
            ("a/b/g", &big),
            ("c/h", &big),
        ]);
        fs::hard_link(t.path().join("a/f"), t.path().join("a/b/f2")).unwrap();
        std::os::unix::fs::symlink("some/where", t.path().join("c/link")).unwrap();
        for depth in [0, 1] {
            let want = real_du(t.path(), depth);
            assert_eq!(du_column(&Fake, t.path(), depth), want);
            assert_eq!(du_column(&NotBtrfs, t.path(), depth), want);
        }
    }

    /// `CSDU_TREE=/some/tree cargo test --release -- --ignored`: the same on a real tree.
    #[test]
    #[ignore = "needs CSDU_TREE"]
    fn second_size_matches_du_on_a_real_tree() {
        struct NoExtents;
        impl Backend for NoExtents {
            fn btrfs_id(&self, _: &Path) -> io::Result<Option<[u8; 16]>> {
                Ok(Some([1; 16]))
            }
            fn is_stub(&self, _: &Path, _: u64) -> io::Result<bool> {
                Ok(false)
            }
            fn extents(&self, _: &File, _: u64, _: &mut dyn FnMut(Extent)) -> io::Result<()> {
                Ok(())
            }
        }
        let tree = PathBuf::from(std::env::var_os("CSDU_TREE").expect("CSDU_TREE is not set"));
        // Compare totals: du gives a hardlink to whichever directory it reads first.
        assert_eq!(du_column(&NoExtents, &tree, 0), real_du(&tree, 0));
    }

    #[test]
    fn non_btrfs_uses_st_blocks_and_says_so() {
        let t = tree(&[("a/f", "some text")]);
        let opts = Options { cross: true, ..D1 };
        let f = scan(&NotBtrfs, &[t.path().to_owned()], opts);
        let got = tally(f.rows, f.chunks, &f.estimated);
        assert!(
            got.iter()
                .all(|e| e.size.disk == e.size.du && e.size.disk > 0)
        );
        assert!(got.iter().all(|e| e.size.estimated));
    }
}
