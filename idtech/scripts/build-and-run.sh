#!/usr/bin/env bash
# build-and-run.sh — build plane-demo (incremental, CMake cache reused),
# run --self-test, then launch it. Default: build, self-test, run.
# --all: full project gate first (Rule A: 4 presets + ctest + engine tests).
#
# Usage:
#   scripts/build-and-run.sh [--all] [--headless] [--clean]
#
# The windowed launch blocks until the game exits. --headless instead
# takes one screenshot (mktemp path, printed) and exits.
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "$SCRIPT_DIR/.." && pwd)"
cd -- "$PROJECT_ROOT"

PRESETS=(gcc-debug gcc-release clang-debug clang-tsan)
BUILD_DIR="games/plane-demo/build"
BIN="$BUILD_DIR/plane-demo"

die() { printf 'build-and-run: %s\n' "$*" >&2; exit 1; }
usage_error() { printf 'build-and-run: %s\n' "$*" >&2; usage >&2; exit 2; }

usage() {
    cat <<'EOF'
Usage: scripts/build-and-run.sh [--all] [--headless] [--clean] [--help]

Default: build plane-demo (incremental; CMake cache reused), run
--self-test, then launch it (blocks until the game exits).
  --all       Run the full project gate first: all 4 CMake presets with
              ctest, then scripts/tests/build-engine.test.sh.
  --headless  Skip the window; take one lavapipe screenshot instead.
  --clean     Wipe build dirs (and preset dirs under --all) first.
  --help      This text.
EOF
}

ALL=0
HEADLESS=0
CLEAN=0
while [ $# -gt 0 ]; do
    case "$1" in
        --all) ALL=1 ;;
        --headless) HEADLESS=1 ;;
        --clean) CLEAN=1 ;;
        --help|-h) usage; exit 0 ;;
        *) usage_error "unknown option: $1" ;;
    esac
    shift
done

# Preflight: never let CMake surface a raw "build tool execution failed".
command -v cmake >/dev/null 2>&1 || die "'cmake' not found on PATH — install CMake (>= 3.28), then re-run."
NINJA="$(command -v ninja || command -v ninja-build || true)"
[ -n "$NINJA" ] || die "'ninja' not found on PATH — install it (e.g. apt install ninja-build), then re-run."

if [ "$CLEAN" = 1 ]; then
    rm -rf -- "$BUILD_DIR"
    if [ "$ALL" = 1 ]; then
        for preset in "${PRESETS[@]}"; do rm -rf -- "build/$preset"; done
    fi
fi

configure_plane_demo() {
    # Only configure when there is no usable cache; otherwise cmake --build
    # reuses objects and re-runs configure itself if inputs changed.
    local cache="$BUILD_DIR/CMakeCache.txt"
    if [ -f "$cache" ]; then
        local make_prog home_dir
        make_prog="$(sed -n 's/^CMAKE_MAKE_PROGRAM:FILEPATH=//p' "$cache" || true)"
        home_dir="$(sed -n 's/^CMAKE_HOME_DIRECTORY:INTERNAL=//p' "$cache" || true)"
        if [ "$home_dir" != "$PROJECT_ROOT/games/plane-demo" ]; then
            # Foreign cache: repointing the make program would hard-error
            # on the home mismatch, so wipe and fall through to fresh.
            printf 'build-and-run: cache was configured from %s; reconfiguring\n' \
                "${home_dir:-<unknown>}" >&2
            rm -rf -- "$BUILD_DIR"
        elif [ -n "$make_prog" ] && [ ! -x "$make_prog" ]; then
            # Stale cache from a different install: repoint in place so
            # incremental state survives (do not nuke the build dir).
            printf 'build-and-run: cached CMAKE_MAKE_PROGRAM=%s is missing; repointing to %s\n' \
                "$make_prog" "$NINJA" >&2
            cmake -S games/plane-demo -B "$BUILD_DIR" -G Ninja \
                -DCMAKE_MAKE_PROGRAM="$NINJA" -DCMAKE_BUILD_TYPE=Debug \
                || die "reconfigure failed; try: scripts/build-and-run.sh --clean"
            return 0
        else
            return 0
        fi
    fi
    cmake -S games/plane-demo -B "$BUILD_DIR" -G Ninja \
        -DCMAKE_MAKE_PROGRAM="$NINJA" -DCMAKE_BUILD_TYPE=Debug \
        || die "configure failed; if this looks like a tool-not-found error, try: scripts/build-and-run.sh --clean"
}

build_plane_demo() {
    local t0=$SECONDS
    configure_plane_demo
    cmake --build "$BUILD_DIR" \
        || die "build failed; if this looks like a tool-not-found error, try: scripts/build-and-run.sh --clean"
    printf 'build-and-run: built in %ss\n' "$((SECONDS - t0))"
}

if [ "$ALL" = 1 ]; then
    for preset in "${PRESETS[@]}"; do
        printf 'build-and-run: gate preset %s\n' "$preset"
        cmake --preset "$preset" || die "gate: configure $preset failed"
        cmake --build --preset "$preset" || die "gate: build $preset failed"
        ctest --preset "$preset" || die "gate: ctest $preset failed"
    done
    ./scripts/tests/build-engine.test.sh || die "gate: build-engine tests failed"
fi

build_plane_demo

if ! "$BIN" --self-test; then
    die "plane-demo --self-test failed — see output above; not launching."
fi

if [ "$HEADLESS" = 1 ]; then
    shot="$(mktemp --suffix=.ppm)" || die "mktemp failed"
    printf 'build-and-run: headless screenshot -> %s\n' "$shot"
    lvpenv="$(ls /usr/share/vulkan/icd.d/lvp_icd.*.json 2>/dev/null | head -1 || true)"
    [ -n "$lvpenv" ] || die "--headless needs a lavapipe ICD (/usr/share/vulkan/icd.d/lvp_icd.*.json); none found on this system."
    VK_ICD_FILENAMES="$lvpenv" \
        "$BIN" --headless --screenshot "$shot" --z -5 \
        || die "headless run failed"
    exit 0
fi

if [ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
    printf 'build-and-run: warning: no DISPLAY/WAYLAND_DISPLAY set; launch may fail (try --headless)\n' >&2
fi
printf 'build-and-run: launching %s (blocks until exit)\n' "$BIN"
exec "$BIN"
