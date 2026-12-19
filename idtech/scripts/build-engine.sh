#!/usr/bin/env bash
# shellcheck shell=bash

# Build a vendored CMake engine from a temporary patched copy.
#
# The vendor checkout is treated as read-only input: it must be a clean Git
# worktree, and patches are applied only to a temporary copy. This makes
# game-specific engine changes reproducible without dirtying upstream sources.

set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "$SCRIPT_DIR/.." && pwd)"

NAME=""
SOURCE=""
CMAKE_SOURCE=""
BUILD_TYPE="Debug"
GENERATOR="Ninja"
CXX_COMPILER="clang++"
JOBS="${JOBS:-2}"
TEMP_ROOT="${IDTECH_BUILD_TMP:-/tmp/opencode}"
TARGET=""
MODE="build"

PATCHES=()
CMAKE_ARGS=()

die() {
  printf 'build-engine: %s\n' "$*" >&2
  exit 1
}

usage_error() {
  printf 'build-engine: %s\n' "$*" >&2
  printf 'Usage: %s --name NAME --source DIR --cmake-source DIR [--patch FILE]... [options]\n' "${0##*/}" >&2
  exit 2
}

usage() {
  cat <<'EOF'
Usage: build-engine.sh --name NAME --source DIR --cmake-source DIR [options]

Build a vendored CMake engine from a temporary patched copy.

Required:
  --name NAME           Label used for temporary source/build directories.
  --source DIR          Clean Git vendor checkout (for example vendor/idtech45).
  --cmake-source DIR    CMake source directory inside the vendor checkout.

Patches:
  --patch FILE          Apply FILE to the temporary copy, in argument order.
                        Repeat for a patch stack.

Build options:
  --build-type TYPE     CMake build type (default: Debug).
  --generator NAME      CMake generator (default: Ninja).
  --cxx-compiler NAME   C++ compiler (default: clang++).
  --jobs N              Parallel build jobs (default: $JOBS or 2).
  --target NAME         Build only this CMake target.
  --cmake-arg ARG       Extra -D CMake definition. Repeat as needed.

Workspace:
  --temp-root DIR       Parent for temporary copies (default: $IDTECH_BUILD_TMP
                        or /tmp/opencode).
  --check-patches       Copy and apply patches, then stop before CMake.
  --dry-run             Copy and apply patches, print CMake commands, stop.

Relative --source and --patch paths are resolved from the current directory
first, then from the idtech project root.
EOF
}

resolve_path() {
  local path="$1"

  if [[ "$path" = /* ]]; then
    printf '%s\n' "$path"
    return
  fi

  if [[ -e "$path" ]]; then
    (cd -- "$(dirname -- "$path")" && printf '%s/%s\n' "$(pwd -P)" "$(basename -- "$path")")
    return
  fi

  if [[ -e "$PROJECT_ROOT/$path" ]]; then
    (cd -- "$(dirname -- "$PROJECT_ROOT/$path")" && printf '%s/%s\n' "$(pwd -P)" "$(basename -- "$PROJECT_ROOT/$path")")
    return
  fi

  printf '%s\n' "$path"
}

require_value() {
  if [[ $# -lt 2 || -z "${2:-}" ]]; then
    usage_error "missing value for $1"
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --name)
      require_value "$@"
      NAME="$2"
      shift 2
      ;;
    --source)
      require_value "$@"
      SOURCE="$2"
      shift 2
      ;;
    --cmake-source)
      require_value "$@"
      CMAKE_SOURCE="$2"
      shift 2
      ;;
    --patch)
      require_value "$@"
      PATCHES+=("$2")
      shift 2
      ;;
    --build-type)
      require_value "$@"
      BUILD_TYPE="$2"
      shift 2
      ;;
    --generator)
      require_value "$@"
      GENERATOR="$2"
      shift 2
      ;;
    --cxx-compiler)
      require_value "$@"
      CXX_COMPILER="$2"
      shift 2
      ;;
    --jobs)
      require_value "$@"
      JOBS="$2"
      shift 2
      ;;
    --target)
      require_value "$@"
      TARGET="$2"
      shift 2
      ;;
    --cmake-arg)
      require_value "$@"
      if [[ "$2" != -D* || "$2" == -D ]]; then
        usage_error "--cmake-arg expects a -D definition, got: $2"
      fi
      CMAKE_ARGS+=("$2")
      shift 2
      ;;
    --temp-root)
      require_value "$@"
      TEMP_ROOT="$2"
      shift 2
      ;;
    --check-patches)
      MODE="check-patches"
      shift
      ;;
    --dry-run)
      MODE="dry-run"
      shift
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      usage_error "unknown option: $1"
      ;;
  esac
done

if [[ -z "$NAME" || -z "$SOURCE" || -z "$CMAKE_SOURCE" ]]; then
  usage_error "--name, --source, and --cmake-source are required"
fi

if [[ ! "$NAME" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; then
  usage_error "--name must start with a letter or digit and contain only letters, digits, '.', '_', or '-'"
fi

if [[ ! "$JOBS" =~ ^[0-9]+$ || "$JOBS" -le 0 ]]; then
  usage_error "--jobs must be a positive integer, got: $JOBS"
fi

if [[ -z "$BUILD_TYPE" || -z "$GENERATOR" || -z "$CXX_COMPILER" ]]; then
  usage_error "--build-type, --generator, and --cxx-compiler must not be empty"
fi

SOURCE="$(resolve_path "$SOURCE")"
if [[ ! -d "$SOURCE" ]]; then
  die "source is not a directory: $SOURCE"
fi

if ! git -C "$SOURCE" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  die "source is not a Git worktree: $SOURCE"
fi

if [[ -n "$(git -C "$SOURCE" status --porcelain --untracked-files=all)" ]]; then
  die "refusing dirty vendor checkout: $SOURCE"
fi

SOURCE_HEAD="$(git -C "$SOURCE" rev-parse --verify HEAD)"

RESOLVED_PATCHES=()
if (( ${#PATCHES[@]} )); then
  for patch in "${PATCHES[@]}"; do
    resolved_patch="$(resolve_path "$patch")"
    if [[ ! -f "$resolved_patch" || ! -s "$resolved_patch" ]]; then
      die "patch is missing or empty: $patch"
    fi
    RESOLVED_PATCHES+=("$resolved_patch")
  done
fi

mkdir -p "$TEMP_ROOT"

SRC_DIR="$(mktemp -d "$TEMP_ROOT/$NAME-src.XXXXXX")"
BUILD_DIR="$(mktemp -d "$TEMP_ROOT/$NAME-build.XXXXXX")"

printf 'Vendor source: %s (%s)\n' "$SOURCE" "$SOURCE_HEAD"
printf 'Patched source: %s\n' "$SRC_DIR"
printf 'Build directory: %s\n' "$BUILD_DIR"

cp -a "$SOURCE/." "$SRC_DIR/"

if [[ "$(git -C "$SRC_DIR" rev-parse --verify HEAD)" != "$SOURCE_HEAD" ]]; then
  die "temporary source copy has a different HEAD than the vendor checkout"
fi

if [[ ! -d "$SRC_DIR/$CMAKE_SOURCE" ]]; then
  die "cmake-source is not a directory in source copy: $CMAKE_SOURCE"
fi

if (( ${#RESOLVED_PATCHES[@]} )); then
  for patch in "${RESOLVED_PATCHES[@]}"; do
    printf 'Applying patch: %s\n' "$patch"
    git -C "$SRC_DIR" apply --check --whitespace=nowarn "$patch"
    git -C "$SRC_DIR" apply --whitespace=nowarn "$patch"
  done
fi

if [[ "$MODE" == "check-patches" ]]; then
  printf 'Patches apply cleanly; skipping CMake.\n'
  exit 0
fi

CONFIGURE_CMD=(cmake -S "$SRC_DIR/$CMAKE_SOURCE" -B "$BUILD_DIR" -G "$GENERATOR" -DCMAKE_BUILD_TYPE="$BUILD_TYPE")
if [[ -n "$CXX_COMPILER" ]]; then
  CONFIGURE_CMD+=(-DCMAKE_CXX_COMPILER="$CXX_COMPILER")
fi
if (( ${#CMAKE_ARGS[@]} )); then
  CONFIGURE_CMD+=("${CMAKE_ARGS[@]}")
fi

BUILD_CMD=(cmake --build "$BUILD_DIR" -j "$JOBS")
if [[ -n "$TARGET" ]]; then
  BUILD_CMD+=(--target "$TARGET")
fi

if [[ "$MODE" == "dry-run" ]]; then
  printf 'Dry run; would run:\n'
  printf '  %q' "${CONFIGURE_CMD[@]}"
  printf '\n'
  printf '  %q' "${BUILD_CMD[@]}"
  printf '\n'
  exit 0
fi

"${CONFIGURE_CMD[@]}"
"${BUILD_CMD[@]}"

printf 'Build complete: %s\n' "$BUILD_DIR"
