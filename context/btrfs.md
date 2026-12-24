# btrfs: true on-disk sizes from userspace

- `st_blocks` is the **uncompressed** size. The compressed size is `disk_num_bytes` in
  `btrfs_file_extent_item`, one item per extent, key `(ino, EXTENT_DATA=108, file offset)`.
- Only `BTRFS_IOC_TREE_SEARCH{,_V2}` returns it, and both need `CAP_SYS_ADMIN` (`capable()`, so a user
  namespace does not help). Docs claiming `tree_id = 0` works unprivileged are wrong (EPERM on 7.3).
  FIEMAP has no physical length (checked in 7.4 uapi; the 2024 patches are not in it).
- `tree_id = 0` searches the subvolume that the fd belongs to.
- v2 args: 104-byte key, `u64 buf_size`, then the buffer (kernel caps it at 16 MiB). Results are a
  32-byte header (host-endian) + item (little-endian, unaligned). Min/max keys are compound.
  `nr_items` is overwritten: reset it on every call. Too-small buffer for the first item: EOVERFLOW.
- The kernel stops early only when the next item doesn't fit, so spare room for one more
  (32 + 53 bytes) means done; no second call needed.
- Item: `ram_bytes`@8, `compression`@16, `type`@20 (0 inline, 1 regular, 2 prealloc),
  `disk_bytenr`@21, `disk_num_bytes`@29, `num_bytes`@45; 53 bytes. **Inline items have only the first
  21 bytes**, then data, so they can be shorter than 53. `disk_bytenr == 0` is a hole.
- Shared data: same `disk_bytenr` in the same filesystem. Every subvolume has its own `st_dev`, so
  identify the filesystem by `fsid` (`BTRFS_IOC_FS_INFO`, unprivileged), not `st_dev`.
  `(st_dev, st_ino)` still identifies an inode, since inode numbers repeat between subvolumes.
- Inline data has no address, but snapshots share the leaf it is in. The search header's `transid` is
  the **leaf's** generation (`copy_to_sk`), so same (inode number, `transid`, item bytes) = same leaf.
  Exception: leaves rewritten by two snapshots in one transaction get the same generation.
- A snapshot doesn't include nested subvolumes: each becomes an empty stub directory, inode 2, with
  the superblock's `st_dev` and no ioctls (ENOTTY). An ext4 root is inode 2 too, so check `statfs`.
- Data not yet written back has no extent item: `syncfs()` first if it matters.

Used in: `csdu/src/btrfs.rs`
