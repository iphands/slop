//! The btrfs ioctls csdu needs, written from `linux/btrfs.h` and `linux/btrfs_tree.h`.
//!
//! Search arguments and result headers are in host byte order; item bodies are the on-disk
//! format, which is little-endian and unaligned. Everything is read by explicit offset with
//! bounds checks, so there are no `repr(packed)` structs to borrow from.

use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::os::fd::AsRawFd;

const EXTENT_DATA_KEY: u32 = 108;

/// `struct btrfs_ioctl_search_key`, plus the `buf_size` field that follows it in the v2 args.
const KEY_LEN: usize = 104;
const ARGS_LEN: usize = KEY_LEN + 8;
/// `struct btrfs_ioctl_search_header`.
const HEADER_LEN: usize = 32;
/// `struct btrfs_file_extent_item`; an inline item stores its data from `INLINE_START` on.
const ITEM_LEN: usize = 53;
const INLINE_START: usize = 21;
/// `struct btrfs_ioctl_fs_info_args`.
const FS_INFO_LEN: usize = 1024;

const BUF_LEN: usize = 64 * 1024;
/// The kernel's own cap on the result buffer.
const BUF_MAX: usize = 16 * 1024 * 1024;

const fn ioc(dir: u32, nr: u32, size: usize) -> libc::Ioctl {
    ((dir << 30) | ((size as u32) << 16) | (0x94 << 8) | nr) as libc::Ioctl
}
const TREE_SEARCH_V2: libc::Ioctl = ioc(3, 17, ARGS_LEN);
const FS_INFO: libc::Ioctl = ioc(2, 31, FS_INFO_LEN);

/// Data that occupies disk space on behalf of a file. Holes are never reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    /// Within one filesystem, equal ids are the same bytes on disk. This is the disk address, or
    /// `inline_id` for data stored inline in metadata.
    pub id: u64,
    /// Bytes stored on disk, after compression.
    pub disk: u64,
    /// Bytes before compression.
    pub raw: u64,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("unexpected btrfs data: {what}"),
    )
}

fn le64(b: &[u8], at: usize) -> io::Result<u64> {
    let s = b
        .get(at..at + 8)
        .ok_or_else(|| bad("truncated extent item"))?;
    Ok(u64::from_le_bytes(s.try_into().unwrap()))
}

/// Identifies data stored inline in a metadata leaf. Snapshots share whole leaves, so the same file
/// in two of them is stored once until one of them rewrites the leaf, which changes `leaf_gen`.
///
/// Leaves rewritten by two snapshots in the same transaction can't be told apart, so an unchanged
/// file in both counts once instead of twice.
fn inline_id(ino: u64, leaf_gen: u64, item: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    (ino, leaf_gen, item).hash(&mut h);
    // Odd, so never equal to a disk address: those are multiples of the sector size.
    h.finish() | 1
}

/// Parse a file extent item, found in a leaf of generation `leaf_gen`. `Ok(None)` is a hole.
fn parse_item(ino: u64, leaf_gen: u64, item: &[u8]) -> io::Result<Option<Extent>> {
    if item.len() < INLINE_START {
        return Err(bad("truncated extent item"));
    }
    let raw = le64(item, 8)?;
    match item[20] {
        // Inline items are often shorter than ITEM_LEN: only the first 21 bytes are header.
        0 => Ok(Some(Extent {
            id: inline_id(ino, leaf_gen, item),
            disk: (item.len() - INLINE_START) as u64,
            raw,
        })),
        // Regular or preallocated.
        1 | 2 => {
            if item.len() != ITEM_LEN {
                return Err(bad("extent item has the wrong length"));
            }
            let addr = le64(item, 21)?;
            let disk = le64(item, 29)?;
            Ok((addr != 0).then_some(Extent {
                id: addr,
                disk,
                raw,
            }))
        }
        t => Err(bad(&format!("unknown extent type {t}"))),
    }
}

/// Search arguments followed by the result area. `u64` storage keeps it aligned for the kernel.
pub struct SearchBuf(Vec<u64>);

impl Default for SearchBuf {
    fn default() -> Self {
        Self::with_result_len(BUF_LEN)
    }
}

impl SearchBuf {
    fn with_result_len(len: usize) -> Self {
        Self(vec![0; (ARGS_LEN + len).div_ceil(8)])
    }

    fn result_len(&self) -> usize {
        self.0.len() * 8 - ARGS_LEN
    }

    fn prepare(&mut self, ino: u64, min_offset: u64) {
        let types = u64::from(EXTENT_DATA_KEY);
        // tree_id 0 means "the subvolume that the file belongs to".
        self.0[..ARGS_LEN / 8].copy_from_slice(&[
            0, // tree_id
            ino,
            ino,
            min_offset,
            u64::MAX, // max_offset
            0,
            u64::MAX, // min, max transid
            types | (types << 32),
            pair(u32::MAX, 0), // nr_items, padding
            0,
            0,
            0,
            0,
            0,
        ]);
        self.0[KEY_LEN / 8] = self.result_len() as u64;
    }

    fn nr_items(&self) -> u32 {
        u32::from_ne_bytes(self.bytes()[64..68].try_into().unwrap())
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: u64 has no padding, u8 has no alignment or validity requirement, and the
        // length covers exactly the same allocation.
        unsafe { std::slice::from_raw_parts(self.0.as_ptr().cast(), self.0.len() * 8) }
    }

    #[cfg(test)]
    fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as for `bytes`, and every byte pattern is a valid u64.
        unsafe { std::slice::from_raw_parts_mut(self.0.as_mut_ptr().cast(), self.0.len() * 8) }
    }
}

/// Two consecutive `u32` fields as one host-order `u64` word.
fn pair(first: u32, second: u32) -> u64 {
    let mut b = [0; 8];
    b[..4].copy_from_slice(&first.to_ne_bytes());
    b[4..].copy_from_slice(&second.to_ne_bytes());
    u64::from_ne_bytes(b)
}

/// Call `f` for every extent of a file. Needs `CAP_SYS_ADMIN`.
pub fn extents(
    file: &File,
    ino: u64,
    buf: &mut SearchBuf,
    f: &mut dyn FnMut(Extent),
) -> io::Result<()> {
    page_through(ino, buf, f, |b| {
        // SAFETY: the buffer is laid out as btrfs_ioctl_search_args_v2, and buf_size, set by
        // `prepare`, is the space that really follows the arguments.
        match unsafe { libc::ioctl(file.as_raw_fd(), TREE_SEARCH_V2, b.0.as_mut_ptr()) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    })
}

fn page_through(
    ino: u64,
    buf: &mut SearchBuf,
    f: &mut dyn FnMut(Extent),
    mut search: impl FnMut(&mut SearchBuf) -> io::Result<()>,
) -> io::Result<()> {
    let mut min_offset = 0;
    loop {
        buf.prepare(ino, min_offset);
        if let Err(e) = search(buf) {
            // A single item larger than the whole buffer.
            if e.raw_os_error() == Some(libc::EOVERFLOW) && buf.result_len() < BUF_MAX {
                *buf = SearchBuf::with_result_len((buf.result_len() * 4).min(BUF_MAX));
                continue;
            }
            return Err(e);
        }

        let nr = buf.nr_items();
        let results = &buf.bytes()[ARGS_LEN..];
        let mut pos = 0;
        let mut last = 0;
        for _ in 0..nr {
            let head = results
                .get(pos..pos + HEADER_LEN)
                .ok_or_else(|| bad("truncated search result"))?;
            let word = |at: usize| u64::from_ne_bytes(head[at..at + 8].try_into().unwrap());
            let half = |at: usize| u32::from_ne_bytes(head[at..at + 4].try_into().unwrap());
            pos += HEADER_LEN;
            let len = half(28) as usize;
            let item = results
                .get(pos..pos + len)
                .ok_or_else(|| bad("truncated search result"))?;
            pos += len;
            last = word(16);
            if word(8) != ino || half(24) != EXTENT_DATA_KEY {
                continue;
            }
            if let Some(extent) = parse_item(ino, word(0), item)? {
                f(extent);
            }
        }

        // The kernel stops early only when the next item does not fit. Past the first item (the
        // only one that can be inline) they all have the same size, so room for one more means
        // there are none left, and most files need just one call.
        if nr == 0 || results.len() - pos >= HEADER_LEN + ITEM_LEN {
            return Ok(());
        }
        match last.checked_add(1) {
            Some(next) => min_offset = next,
            None => return Ok(()),
        }
    }
}

/// The filesystem's UUID. Subvolumes each have their own `st_dev`, but share this and the
/// disk address space. Works without privileges.
pub fn fsid(file: &File) -> io::Result<[u8; 16]> {
    let mut args = [0u64; FS_INFO_LEN / 8];
    // SAFETY: the buffer has the size encoded in the request number.
    if unsafe { libc::ioctl(file.as_raw_fd(), FS_INFO, args.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut id = [0; 16];
    id[..8].copy_from_slice(&args[2].to_ne_bytes());
    id[8..].copy_from_slice(&args[3].to_ne_bytes());
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: u8, addr: u64, disk: u64, raw: u64) -> Vec<u8> {
        let mut b = vec![0; ITEM_LEN];
        b[8..16].copy_from_slice(&raw.to_le_bytes());
        b[16] = 3; // zstd
        b[20] = kind;
        b[21..29].copy_from_slice(&addr.to_le_bytes());
        b[29..37].copy_from_slice(&disk.to_le_bytes());
        b
    }

    fn inline(payload: usize, raw: u64) -> Vec<u8> {
        let mut b = item(0, 0, 0, raw);
        b.resize(INLINE_START + payload, 0);
        b
    }

    /// Imitates the kernel's search over a file's `(offset, item)` list; counts the calls.
    fn run(items: &[(u64, Vec<u8>)], buf: &mut SearchBuf) -> io::Result<(Vec<Extent>, usize)> {
        let (mut got, mut calls) = (Vec::new(), 0);
        page_through(7, buf, &mut |e| got.push(e), |b| {
            calls += 1;
            let min = b.0[3];
            let cap = b.result_len();
            let (mut pos, mut nr) = (0, 0u32);
            for (off, it) in items.iter().filter(|(off, _)| *off >= min) {
                if HEADER_LEN + it.len() > cap && nr == 0 {
                    return Err(io::Error::from_raw_os_error(libc::EOVERFLOW));
                }
                if pos + HEADER_LEN + it.len() > cap {
                    break;
                }
                let out = &mut b.bytes_mut()[ARGS_LEN + pos..];
                out[8..16].copy_from_slice(&7u64.to_ne_bytes());
                out[16..24].copy_from_slice(&off.to_ne_bytes());
                out[24..28].copy_from_slice(&EXTENT_DATA_KEY.to_ne_bytes());
                out[28..32].copy_from_slice(&(it.len() as u32).to_ne_bytes());
                out[32..32 + it.len()].copy_from_slice(it);
                pos += HEADER_LEN + it.len();
                nr += 1;
            }
            b.bytes_mut()[64..68].copy_from_slice(&nr.to_ne_bytes());
            Ok(())
        })?;
        Ok((got, calls))
    }

    #[test]
    fn request_numbers() {
        assert_eq!(TREE_SEARCH_V2 as u32, 0xC070_9411);
        assert_eq!(FS_INFO as u32, 0x8400_941F);
    }

    #[test]
    fn search_key_layout() {
        let mut b = SearchBuf::default();
        b.prepare(42, 4096);
        let u32_at = |at: usize| u32::from_ne_bytes(b.bytes()[at..at + 4].try_into().unwrap());
        assert_eq!(b.0[..7], [0, 42, 42, 4096, u64::MAX, 0, u64::MAX]);
        assert_eq!(
            (u32_at(56), u32_at(60), u32_at(64), u32_at(68)),
            (108, 108, u32::MAX, 0)
        );
        assert_eq!(b.0[9..13], [0; 4]);
        assert_eq!(b.0[13], BUF_LEN as u64);
    }

    #[test]
    fn regular_and_prealloc() {
        let want = Extent {
            id: 1 << 20,
            disk: 4096,
            raw: 131072,
        };
        assert_eq!(
            parse_item(7, 1, &item(1, 1 << 20, 4096, 131072)).unwrap(),
            Some(want)
        );
        assert_eq!(
            parse_item(7, 1, &item(2, 1 << 20, 4096, 131072)).unwrap(),
            Some(want)
        );
    }

    #[test]
    fn hole_is_nothing() {
        assert_eq!(parse_item(7, 1, &item(1, 0, 0, 8192)).unwrap(), None);
    }

    #[test]
    fn inline_shorter_and_longer_than_a_regular_item() {
        for payload in [0, 1, 31, 32, 2000] {
            let got = parse_item(7, 1, &inline(payload, 3000)).unwrap().unwrap();
            assert_eq!((got.disk, got.raw), (payload as u64, 3000));
        }
    }

    #[test]
    fn inline_data_is_the_same_only_in_a_shared_leaf() {
        let a = inline(10, 10);
        let mut b = a.clone();
        b[INLINE_START] = 1;
        let id = inline_id(7, 1, &a);
        assert_eq!(id, inline_id(7, 1, &a));
        // Another file with the same contents, a rewritten leaf, other contents.
        for other in [
            inline_id(8, 1, &a),
            inline_id(7, 2, &a),
            inline_id(7, 1, &b),
        ] {
            assert_ne!(id, other);
        }
        assert_eq!(id % 2, 1);
    }

    #[test]
    fn leaf_generation_comes_from_the_search_header() {
        let id = |leaf_gen: u64| {
            let mut got = Vec::new();
            page_through(7, &mut SearchBuf::default(), &mut |e| got.push(e), |b| {
                let it = inline(10, 10);
                let out = &mut b.bytes_mut()[ARGS_LEN..];
                out[..8].copy_from_slice(&leaf_gen.to_ne_bytes());
                out[8..16].copy_from_slice(&7u64.to_ne_bytes());
                out[24..28].copy_from_slice(&EXTENT_DATA_KEY.to_ne_bytes());
                out[28..32].copy_from_slice(&(it.len() as u32).to_ne_bytes());
                out[32..32 + it.len()].copy_from_slice(&it);
                b.bytes_mut()[64..68].copy_from_slice(&1u32.to_ne_bytes());
                Ok(())
            })
            .unwrap();
            got[0].id
        };
        assert_eq!(id(5), inline_id(7, 5, &inline(10, 10)));
        assert_ne!(id(5), id(6));
    }

    #[test]
    fn malformed_items_are_errors() {
        assert!(parse_item(7, 1, &[]).is_err());
        assert!(parse_item(7, 1, &[0; INLINE_START - 1]).is_err());
        assert!(parse_item(7, 1, &item(1, 1, 1, 1)[..ITEM_LEN - 1]).is_err());
        assert!(parse_item(7, 1, &item(9, 1, 1, 1)).is_err());
    }

    #[test]
    fn small_files_take_one_call() {
        let mut buf = SearchBuf::default();
        assert_eq!(run(&[], &mut buf).unwrap(), (vec![], 1));
        let (got, calls) = run(
            &[(0, inline(10, 12)), (4096, item(1, 4096, 1, 2))],
            &mut buf,
        )
        .unwrap();
        assert_eq!((got.len(), calls), (2, 1));
    }

    #[test]
    fn paging_returns_every_extent_once() {
        let per_page = BUF_LEN / (HEADER_LEN + ITEM_LEN);
        for n in [per_page - 1, per_page, per_page + 1, 3 * per_page + 5] {
            let items: Vec<_> = (0..n as u64)
                .map(|i| (i * 4096, item(1, (i + 1) * 4096, 1, 1)))
                .collect();
            let (got, calls) = run(&items, &mut SearchBuf::default()).unwrap();
            assert!(
                got.iter()
                    .map(|e| e.id)
                    .eq((1..=n as u64).map(|i| i * 4096)),
                "{n}"
            );
            assert!(calls <= n / per_page + 1);
        }
    }

    #[test]
    fn oversized_item_grows_the_buffer() {
        let mut buf = SearchBuf::with_result_len(64);
        let (got, _) = run(&[(0, inline(2000, 2000))], &mut buf).unwrap();
        assert_eq!((got.len(), got[0].disk, got[0].raw), (1, 2000, 2000));
    }

    #[test]
    fn lying_result_count_is_an_error() {
        let r = page_through(7, &mut SearchBuf::default(), &mut |_| {}, |b| {
            let end = b.bytes().len();
            b.bytes_mut()[ARGS_LEN..end].fill(0xff);
            Ok(())
        });
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
}
