//! Turns what the scan found into one size per output row, counting everything once.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Mutex;

/// A directory or file that gets its own output row.
#[derive(Clone, Debug)]
pub struct Row {
    /// Index of the command-line path it was found under.
    pub root: usize,
    pub parent: Option<u32>,
    pub path: PathBuf,
    /// A mount point or nested subvolume listed but not descended into.
    pub boundary: bool,
    /// Has a mount point or nested subvolume somewhere inside that was not descended into.
    pub skipped: bool,
}

impl Row {
    /// Path order, which puts a directory before everything inside it.
    pub fn order(&self, other: &Row) -> Ordering {
        self.root
            .cmp(&other.root)
            .then_with(|| self.path.cmp(&other.path))
    }
}

/// Something that takes up disk space. Equal `(space, id)` pairs are the same bytes on disk:
/// an extent in one filesystem, or an inode's own data on one device. Compares by those alone.
#[derive(Clone, Copy, Debug)]
pub struct Chunk {
    pub space: u32,
    pub id: u64,
    pub row: u32,
    pub disk: u64,
    pub raw: u64,
    /// What `du` counts: `st_blocks`, held by the inode's chunk and 0 for shareable extents.
    pub du: u64,
}

impl PartialEq for Chunk {
    fn eq(&self, other: &Chunk) -> bool {
        (self.space, self.id) == (other.space, other.id)
    }
}

impl Eq for Chunk {}

impl Hash for Chunk {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.space, self.id).hash(state);
    }
}

const SHARDS: usize = 256;

/// Every chunk found so far, once each, so that a hundred snapshots of a tree need little more
/// memory than one. Split up so that threads rarely wait for each other.
pub struct Chunks(Vec<Mutex<HashSet<Chunk>>>);

impl Default for Chunks {
    fn default() -> Self {
        Self((0..SHARDS).map(|_| Mutex::default()).collect())
    }
}

impl Chunks {
    /// Add chunks. One that is already there goes to whichever row is first by `precedes`, so the
    /// result does not depend on the order in which the scan finds things.
    pub fn add(
        &self,
        chunks: impl IntoIterator<Item = Chunk>,
        precedes: impl Fn(u32, u32) -> bool,
    ) {
        for c in chunks {
            // Multiplying by 2^64 / phi spreads consecutive ids over the top bits.
            let shard = c.id.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56;
            let mut set = self.0[shard as usize].lock().unwrap();
            match set.get(&c) {
                Some(old) if old.row == c.row || !precedes(c.row, old.row) => {}
                _ => {
                    set.replace(c);
                }
            }
        }
    }

    fn into_iter(self) -> impl Iterator<Item = Chunk> {
        self.0.into_iter().flat_map(|s| s.into_inner().unwrap())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub disk: u64,
    pub raw: u64,
    pub du: u64,
    /// Includes files whose real on-disk size is unknown (not on btrfs).
    pub estimated: bool,
    /// Leaves out a mount point or nested subvolume.
    pub skipped: bool,
}

impl Size {
    pub fn add(&mut self, o: Size) {
        self.disk += o.disk;
        self.raw += o.raw;
        self.du += o.du;
        self.estimated |= o.estimated;
        self.skipped |= o.skipped;
    }
}

#[derive(Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub is_root: bool,
    /// A mount point or nested subvolume listed but not descended into.
    pub boundary: bool,
    pub size: Size,
}

/// Sizes for all rows, in path order.
pub fn tally(rows: Vec<Row>, chunks: Chunks, estimated: &HashSet<u32>) -> Vec<Entry> {
    let mut order: Vec<u32> = (0..rows.len() as u32).collect();
    order.sort_by(|&a, &b| rows[a as usize].order(&rows[b as usize]));
    let mut rank = vec![0u32; rows.len()];
    for (r, &i) in order.iter().enumerate() {
        rank[i as usize] = r as u32;
    }

    let mut sizes: Vec<Size> = order
        .iter()
        .map(|&i| Size {
            skipped: rows[i as usize].skipped || rows[i as usize].boundary,
            ..Size::default()
        })
        .collect();
    for c in chunks.into_iter() {
        sizes[rank[c.row as usize] as usize].add(Size {
            disk: c.disk,
            raw: c.raw,
            du: c.du,
            estimated: estimated.contains(&c.space),
            skipped: false,
        });
    }
    for r in (0..order.len()).rev() {
        if let Some(parent) = rows[order[r] as usize].parent {
            let size = sizes[r];
            sizes[rank[parent as usize] as usize].add(size);
        }
    }

    let mut rows: Vec<Option<Row>> = rows.into_iter().map(Some).collect();
    order
        .iter()
        .zip(sizes)
        .map(|(&i, size)| {
            let row = rows[i as usize].take().unwrap();
            Entry {
                path: row.path,
                is_root: row.parent.is_none(),
                boundary: row.boundary,
                size,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(root: usize, parent: Option<u32>, path: &str) -> Row {
        Row {
            root,
            parent,
            path: path.into(),
            boundary: false,
            skipped: false,
        }
    }

    fn collect(rows: &[Row], chunks: Vec<Chunk>) -> Chunks {
        let all = Chunks::default();
        all.add(chunks, |a, b| {
            rows[a as usize].order(&rows[b as usize]).is_lt()
        });
        all
    }

    fn chunk(row: u32, space: u32, id: u64, disk: u64) -> Chunk {
        Chunk {
            space,
            id,
            row,
            disk,
            raw: disk * 2,
            du: 0,
        }
    }

    fn disks(rows: Vec<Row>, chunks: Vec<Chunk>) -> Vec<(String, u64)> {
        let chunks = collect(&rows, chunks);
        tally(rows, chunks, &HashSet::new())
            .into_iter()
            .map(|e| (e.path.display().to_string(), e.size.disk))
            .collect()
    }

    fn pairs(want: &[(&str, u64)]) -> Vec<(String, u64)> {
        want.iter().map(|(p, n)| (p.to_string(), *n)).collect()
    }

    #[test]
    fn shared_chunk_goes_to_the_first_path_whatever_the_scan_order() {
        let want = pairs(&[(".", 111), ("./a", 101), ("./b", 10)]);
        let a_first = vec![
            row(0, None, "."),
            row(0, Some(0), "./a"),
            row(0, Some(0), "./b"),
        ];
        let b_first = vec![
            row(0, None, "."),
            row(0, Some(0), "./b"),
            row(0, Some(0), "./a"),
        ];
        let chunks = |a, b| {
            vec![
                chunk(b, 0, 5, 100),
                chunk(a, 0, 5, 100),
                chunk(a, 0, 6, 1),
                chunk(b, 0, 7, 10),
            ]
        };
        assert_eq!(disks(a_first, chunks(1, 2)), want);
        assert_eq!(disks(b_first, chunks(2, 1)), want);
    }

    #[test]
    fn repeats_within_one_row_count_once() {
        let rows = vec![row(0, None, ".")];
        assert_eq!(
            disks(rows, vec![chunk(0, 0, 5, 100); 3]),
            pairs(&[(".", 100)])
        );
    }

    #[test]
    fn same_id_in_another_space_is_different_data() {
        let rows = vec![row(0, None, ".")];
        let chunks = vec![chunk(0, 0, 5, 100), chunk(0, 1, 5, 100)];
        assert_eq!(disks(rows, chunks), pairs(&[(".", 200)]));
    }

    #[test]
    fn nested_rows_add_up() {
        let rows = vec![
            row(0, None, "r"),
            row(0, Some(0), "r/a"),
            row(0, Some(1), "r/a/b"),
            // Sorts between "a" and "a/b" as a string, but not as a path.
            row(0, Some(0), "r/a.d"),
        ];
        let chunks = (0..4)
            .map(|i| chunk(i, 0, u64::from(i), 10u64.pow(i)))
            .collect();
        let want = pairs(&[("r", 1111), ("r/a", 110), ("r/a/b", 100), ("r/a.d", 1000)]);
        assert_eq!(disks(rows, chunks), want);
    }

    #[test]
    fn earlier_argument_owns_shared_data() {
        let rows = vec![row(0, None, "z"), row(1, None, "a")];
        let chunks = vec![chunk(1, 0, 5, 100), chunk(0, 0, 5, 100)];
        assert_eq!(disks(rows, chunks), pairs(&[("z", 100), ("a", 0)]));
    }

    #[test]
    fn estimates_mark_their_row_and_its_parents() {
        let rows = vec![
            row(0, None, "."),
            row(0, Some(0), "./a"),
            row(0, Some(0), "./b"),
        ];
        let chunks = collect(&rows, vec![chunk(1, 9, 1, 1), chunk(2, 0, 1, 1)]);
        let got = tally(rows, chunks, &HashSet::from([9]));
        assert_eq!(
            got.iter().map(|e| e.size.estimated).collect::<Vec<_>>(),
            [true, true, false]
        );
    }

    #[test]
    fn skipped_parts_mark_every_row_above_them() {
        let mut rows = vec![
            row(0, None, "."),
            row(0, Some(0), "./deep"),
            row(0, Some(0), "./full"),
            row(0, Some(0), "./list"),
            row(0, Some(3), "./list/mnt"),
        ];
        rows[1].skipped = true;
        rows[4].boundary = true;
        let got = tally(rows, Chunks::default(), &HashSet::new());
        assert_eq!(
            got.iter().map(|e| e.size.skipped).collect::<Vec<_>>(),
            [true, true, false, true, true]
        );
    }

    #[test]
    fn copies_take_no_memory() {
        let all = Chunks::default();
        for _snapshot in 0..100 {
            all.add((0..1000).map(|i| chunk(0, 0, i * 4096, 1)), |_, _| false);
        }
        assert_eq!(all.into_iter().count(), 1000);
    }
}
