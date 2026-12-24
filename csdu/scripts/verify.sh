#!/usr/bin/env bash
# Compare csdu with compsize, byte for byte. Needs root; build first, as yourself:
#   cargo build --release
#   scripts/verify.sh [-t] [TREE...]        (as root)
#
# Always checks a small tree it creates (and removes) under target/, which must be on btrfs.
# Each TREE is only read; it must be idle while this runs. -t also times du, compsize and csdu.
set -uo pipefail
export LC_ALL=C

here=$(cd "$(dirname "$0")/.." && pwd)
csdu=${CSDU:-$here/target/release/csdu}
timing=0
if [[ ${1:-} == -t ]]; then timing=1; shift; fi

die() { echo "verify: $*" >&2; exit 2; }
[[ $EUID -eq 0 ]] || die "must be run as root"
[[ -x $csdu ]] || die "$csdu not found; run 'cargo build --release' first"
for t in compsize btrfs fallocate; do command -v $t >/dev/null || die "$t not found"; done

fails=0
check() { # NAME GOT WANT
    if [[ $2 == "$3" && -n $2 ]]; then echo "ok    $1: $2"
    else echo "FAIL  $1: got '$2', want '$3'"; fails=$((fails + 1)); fi
}

total() { "$csdu" -b -d0 "$@" | tail -n1 | cut -f1; }
du_column() { "$csdu" -b -d0 "$@" | tail -n1 | cut -f2; }

# compsize's total. It says so and prints no table when there is no data at all.
compsize_raw() { compsize -b -x "$1" 2>/dev/null | awk '$1 == "TOTAL" { n = $3 } END { print n + 0 }'; }

# compsize counts a small file stored inline in metadata once per hardlink; csdu counts it once.
# This is how much that adds for the hardlinks inside $1.
inline_extra() {
    local extra=0 n path out
    while IFS= read -r -d '' path; do
        n=${path%%:*} path=${path#*:}
        out=$(compsize -b "$path" 2>/dev/null) || continue
        [[ $out == *" 1 inline"* ]] || continue
        extra=$((extra + (n - 1) * $(awk '$1 == "TOTAL" { print $3 }' <<<"$out")))
    done < <(find "$1" -xdev -type f -links +1 -size -9 -printf '%D:%i %p\0' |
        awk 'BEGIN { RS = ORS = "\0" }
             { id = $1; sub(/^[^ ]* /, ""); n[id]++; path[id] = $0 }
             END { for (id in n) if (n[id] > 1) print n[id] ":" path[id] }')
    echo "$extra"
}
expected() { echo $(($(compsize_raw "$1") - $(inline_extra "$1"))); }

compare_tree() {
    local tree=$1 dir
    check "$tree total" "$(total "$tree")" "$(expected "$tree")"
    check "$tree du column" "$(du_column "$tree")" "$(du -x -s -B1 "$tree" | cut -f1)"
    # Rows, including loose files, add up to the last row.
    check "$tree rows add up" \
        "$("$csdu" -a -b "$tree" | head -n-1 | awk -F'\t' '{ n += $1 } END { printf "%d", n }')" \
        "$(total "$tree")"
    while IFS= read -r -d '' dir; do
        check "$dir" "$(total "$dir")" "$(expected "$dir")"
    done < <(find "$tree" -xdev -mindepth 1 -maxdepth 1 -type d -printf '%D %p\0' |
        awk -v dev="$(stat -c %d "$tree")" 'BEGIN { RS = ORS = "\0" } $1 == dev { sub(/^[^ ]* /, ""); print }')
}

mkdir -p "$here/target"
[[ $(stat -f -c %T "$here/target") == btrfs ]] || die "$here/target is not on btrfs"
fix=$(mktemp -d "$here/target/verify.XXXXXX") || die "cannot create a test tree"
cleanup() {
    local s
    for s in "$fix/snap" "$fix/tree/sub/nested" "$fix/tree/sub"; do
        [[ -d $s ]] && btrfs subvolume delete "$s" >/dev/null
    done
    rm -rf --one-file-system "$fix"
}
trap cleanup EXIT

echo "== generated tree"
t=$fix/tree
mkdir -p "$t"/{a,b,c/deep,empty} "$fix/inline"/{x,y}
yes 'a line that compresses well' | head -c 4M >"$t/a/text"
head -c 3M /dev/urandom >"$t/a/random"
echo hi >"$t/a/tiny"
head -c 1500 /dev/urandom >"$t/a/small"
: >"$t/a/zero"
cp --reflink=always "$t/a/random" "$t/b/reflink"
ln "$t/a/text" "$t/b/hardlink"
head -c 1M /dev/urandom >"$t/b/own"
truncate -s 10M "$t/b/hole"
fallocate -l 2M "$t/b/prealloc"
# Overwrite the middle, which leaves the old extent whole on disk.
head -c 1M /dev/urandom >"$t/c/rewritten"
sync -f "$t"
head -c 64K /dev/urandom | dd of="$t/c/rewritten" bs=64K seek=4 conv=notrunc status=none
# More extents than fit in one search buffer (771).
for ((i = 0; i < 2000; i += 2)); do
    printf '%4096d' "$i" | dd of="$t/c/deep/many" bs=4K seek=$i conv=notrunc status=none
done
echo loose >"$t/loose"
echo 'inline and hardlinked' >"$fix/inline/x/f"
ln "$fix/inline/x/f" "$fix/inline/y/f"
sync -f "$t"
compare_tree "$t"

many=$(compsize -b "$t/c/deep/many" | grep -o '[0-9]* regular extents')
[[ ${many%% *} -gt 771 ]] || check "paging is exercised (extents)" "${many%% *}" "more than 771"
check "inline hardlink counts once" "$(total "$fix/inline")" "$(total "$fix/inline/x")"

echo "== nested subvolume and snapshot"
before=$(total "$t")
btrfs subvolume create "$t/sub" >/dev/null || die "cannot create a subvolume"
head -c 1M /dev/urandom >"$t/sub/file"
btrfs subvolume create "$t/sub/nested" >/dev/null || die "cannot create a nested subvolume"
# Enough small files, stored inline in metadata, to need many leaves for the snapshot to share.
for ((i = 0; i < 500; i++)); do head -c 1000 /dev/urandom >"$t/sub/small$i"; done
sync -f "$t"
sub=$(total "$t/sub")
check "subvolume size" "$sub" "$(compsize_raw "$t/sub")"
check "subvolume left out by default" "$(total "$t")" "$before"
check "subvolume included by --cross" "$(total --cross "$t")" $((before + sub))
btrfs subvolume snapshot "$t/sub" "$fix/snap" >/dev/null || die "cannot create a snapshot"
sync -f "$t"
check "snapshot adds nothing" "$(total --cross "$t/sub" "$fix/snap")" "$sub"
# The snapshot has an empty stub where the nested subvolume was.
for opt in "" --cross; do
    out=$("$csdu" $opt -b "$fix/snap" 2>&1 >/dev/null)
    check "snapshot with a stub, no errors${opt:+ ($opt)}" "status $? '$out'" "status 0 ''"
done
check "stub is not marked" "$("$csdu" -b "$fix/snap" | grep -c 'not scanned')" 0
check "left-out subvolume marks the rows above it" \
    "$("$csdu" -b -d0 "$t" | cut -f4)" "(parts not scanned; use --cross)"

for tree in "$@"; do
    echo "== $tree"
    compare_tree "$tree"
    if ((timing)); then
        TIMEFORMAT='%Rs'
        # The first run fills the page cache for the others.
        du -xs "$tree" >/dev/null 2>&1
        echo -n "du       "; time du -xh --max-depth=1 "$tree" >/dev/null 2>&1
        echo -n "compsize "; time compsize -x "$tree" >/dev/null 2>&1
        echo -n "csdu     "; time "$csdu" "$tree" >/dev/null 2>&1
    fi
done

echo
if ((fails)); then echo "$fails check(s) FAILED"; exit 1; fi
echo "all checks passed"
