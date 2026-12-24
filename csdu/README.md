# csdu

`du -xh --max-depth=1 | sort -h`, but showing the space files really take up on btrfs:
compressed, and with shared data counted once. Next to it is the size `du` would report.

`du` can't show this, because btrfs reports uncompressed sizes in `st_blocks`.

```
cargo build --release     # as yourself
csdu [PATH...]            # as root; default is the current directory
```

Each row is `DISK  DU  PATH`, tab-separated and sorted by DISK:

- **DISK** is the space really used, the same measure as compsize's "Disk Usage".
- **DU** is the uncompressed size `du` reports. It counts reflinked copies every time, and hardlinks once.

A header line is added when the output is a terminal.

| Flag | |
|---|---|
| `-d N` | list N levels of directories (default 1; 0 lists only each PATH) |
| `-a` | list files too |
| `-b` | exact bytes |
| `-r` | largest first |
| `-c` | add the uncompressed size of the data in DISK (shared data once, unlike DU), and the ratio |
| `--cross` | descend into other filesystems and subvolumes |
| `--sync` | flush pending writes first; without it, very recent data is missing |

It needs root because the kernel only shows compressed extent sizes to `CAP_SYS_ADMIN`.

## What DISK counts

- **Everything counts once.** An extent used by several files (reflinks, hardlinks, snapshots)
  goes to the first row in path order. Rows plus loose files in the top directory add up exactly
  to the total, and results don't vary between runs. The other rows look smaller than they would
  alone; `csdu THAT_DIR` gives a directory's standalone size.
- An extent that is only partly used counts in full, because all of it stays on disk.
- Small files stored inline in metadata count their stored bytes, once for all snapshots that
  still share the metadata block. (If two snapshots rewrote that block in the same transaction, there
  are really two copies, but only one is counted.) Holes count nothing.
- Not counted: directories, symlinks and other metadata, and extra RAID or DUP copies.
- Like `du -x`, it stops at mount points, and also at nested subvolumes (which `du -x` walks into),
  unless given `--cross`. Boundary rows are marked `(not scanned; use --cross)`, and rows with a
  boundary somewhere inside `(parts not scanned; use --cross)`. With `--cross`, files that
  aren't on btrfs are counted by `st_blocks` in both columns, and rows that include any are marked.
- With several PATHs, a `total` line is added, and a PATH inside another is skipped.

Exit status: 0 if everything was counted, 1 if some files or PATHs could not be read, 2 if
nothing could be measured.

## Checking it

`cargo test` needs no privileges. `scripts/verify.sh [-t] [TREE...]`, run as root, compares byte
counts with `compsize` on a generated tree and on any idle TREE you name; `-t` adds timings.
The two differ in one case, which the script allows for: compsize counts an inline file again for
each of its hardlinks. The script has not been run yet: `TREE_SEARCH_V2` needs
`CAP_SYS_ADMIN`, which the development container drops even for uid 0, and
`compsize`/`btrfs-progs` were not installed there.
