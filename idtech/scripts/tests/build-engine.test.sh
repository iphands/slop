#!/usr/bin/env bash
# shellcheck shell=bash

# Fixture tests for scripts/build-engine.sh. CMake is stubbed so the tests
# exercise copying, patching, validation, and command construction without
# rebuilding a real engine.

set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "$SCRIPT_DIR/../.." && pwd)"
BUILD_ENGINE="$PROJECT_ROOT/scripts/build-engine.sh"

TEST_TMP="$(mktemp -d "${TMPDIR:-/tmp/opencode}/build-engine-test.XXXXXX")"
FAKE_BIN="$TEST_TMP/bin"
FAKE_CMAKE_LOG="$TEST_TMP/cmake.log"
FIXTURE="$TEST_TMP/vendor-fixture"
PATCH="$TEST_TMP/fixture.patch"

mkdir -p "$FAKE_BIN"

cleanup() {
  if [[ "${BUILD_ENGINE_TEST_KEEP:-0}" != "1" ]]; then
    rm -rf "$TEST_TMP"
  else
    printf 'Test artifacts kept at %s\n' "$TEST_TMP"
  fi
}
trap cleanup EXIT

fail() {
  printf 'FAIL: %s\n' "$*" >&2
  exit 1
}

run_ok() {
  local label="$1"
  shift
  if ! "$@" >"$TEST_TMP/$label.log" 2>&1; then
    printf 'Expected success but command failed: %s\n' "$*" >&2
    cat "$TEST_TMP/$label.log" >&2
    fail "$label"
  fi
}

run_fail() {
  local label="$1"
  shift
  if "$@" >"$TEST_TMP/$label.log" 2>&1; then
    printf 'Expected failure but command succeeded: %s\n' "$*" >&2
    cat "$TEST_TMP/$label.log" >&2
    fail "$label"
  fi
}

assert_vendor_clean() {
  if [[ -n "$(git -C "$FIXTURE" status --porcelain --untracked-files=all)" ]]; then
    fail "vendor fixture is not clean"
  fi
}

# Stub CMake: record every invocation instead of configuring or building.
cat >"$FAKE_BIN/cmake" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> "$FAKE_CMAKE_LOG"
EOF
chmod +x "$FAKE_BIN/cmake"
export FAKE_CMAKE_LOG
export PATH="$FAKE_BIN:$PATH"

# Fixture vendor checkout with one patchable file.
mkdir -p "$FIXTURE/neo"
printf 'line one\nline two\n' >"$FIXTURE/neo/example.txt"
printf 'cmake_minimum_required(VERSION 3.28)\n' >"$FIXTURE/neo/CMakeLists.txt"
git init -q -b master "$FIXTURE"
git -C "$FIXTURE" config user.name "Build Engine Test"
git -C "$FIXTURE" config user.email "build-engine-test@example.invalid"
git -C "$FIXTURE" add neo
git -C "$FIXTURE" commit -q -m "fixture"
printf 'line one\npatched\n' >"$FIXTURE/neo/example.txt"
git -C "$FIXTURE" diff >"$PATCH"
git -C "$FIXTURE" checkout -- neo/example.txt
assert_vendor_clean

# --check-patches applies the patch only to a temporary copy. Use relative
# paths from the test directory to exercise path resolution.
(
  cd "$TEST_TMP" && "$BUILD_ENGINE" \
    --name fixture \
    --source vendor-fixture \
    --cmake-source neo \
    --patch fixture.patch \
    --temp-root "$TEST_TMP/work" \
    --check-patches
) >"$TEST_TMP/check-patches.log" 2>&1 || {
  cat "$TEST_TMP/check-patches.log" >&2
  fail "check-patches"
}
grep -q 'Patches apply cleanly' "$TEST_TMP/check-patches.log" || fail "check-patches did not report success"
[[ ! -e "$FAKE_CMAKE_LOG" ]] || fail "check-patches invoked CMake"
PATCHED_SOURCE="$(awk -F': ' '/^Patched source:/ {print $2}' "$TEST_TMP/check-patches.log")"
grep -q '^patched$' "$PATCHED_SOURCE/neo/example.txt" || fail "patch was not applied to temporary copy"
assert_vendor_clean

# Full build forwards definitions, jobs, and target to the stubbed CMake.
run_ok build "$BUILD_ENGINE" \
  --name fixture \
  --source "$FIXTURE" \
  --cmake-source neo \
  --patch "$PATCH" \
  --temp-root "$TEST_TMP/work" \
  --jobs 3 \
  --target smoke \
  --cmake-arg -DFFMPEG=ON \
  --cmake-arg -DBINKDEC=OFF
grep -q -- '-DFFMPEG=ON' "$FAKE_CMAKE_LOG" || fail "configure did not receive FFMPEG definition"
grep -q -- '-DBINKDEC=OFF' "$FAKE_CMAKE_LOG" || fail "configure did not receive BINKDEC definition"
grep -q -- '--build .* -j 3 --target smoke' "$FAKE_CMAKE_LOG" || fail "build did not receive jobs and target"
assert_vendor_clean

# Dry run prints the planned commands without invoking CMake.
rm -f "$FAKE_CMAKE_LOG"
run_ok dry-run "$BUILD_ENGINE" \
  --name fixture \
  --source "$FIXTURE" \
  --cmake-source neo \
  --patch "$PATCH" \
  --temp-root "$TEST_TMP/work" \
  --dry-run \
  --cmake-arg -DFFMPEG=ON
grep -q 'Dry run; would run:' "$TEST_TMP/dry-run.log" || fail "dry-run did not print planned commands"
grep -q -- '-DFFMPEG=ON' "$TEST_TMP/dry-run.log" || fail "dry-run did not print CMake definition"
[[ ! -e "$FAKE_CMAKE_LOG" ]] || fail "dry-run invoked CMake"

# Dirty vendor checkouts are refused before CMake runs.
printf 'dirty\n' >>"$FIXTURE/neo/example.txt"
run_fail dirty-vendor "$BUILD_ENGINE" \
  --name fixture \
  --source "$FIXTURE" \
  --cmake-source neo \
  --temp-root "$TEST_TMP/work"
[[ ! -e "$FAKE_CMAKE_LOG" ]] || fail "dirty vendor build invoked CMake"
git -C "$FIXTURE" checkout -- neo/example.txt
assert_vendor_clean

# A patch with wrong context is refused before CMake runs.
sed 's/^-line two$/-missing/' "$PATCH" >"$TEST_TMP/bad.patch"
run_fail bad-patch "$BUILD_ENGINE" \
  --name fixture \
  --source "$FIXTURE" \
  --cmake-source neo \
  --patch "$TEST_TMP/bad.patch" \
  --temp-root "$TEST_TMP/work"
[[ ! -e "$FAKE_CMAKE_LOG" ]] || fail "bad patch build invoked CMake"

# Argument validation rejects malformed requests.
run_fail unknown-option "$BUILD_ENGINE" --bogus
run_fail bad-jobs "$BUILD_ENGINE" \
  --name fixture --source "$FIXTURE" --cmake-source neo --jobs 0
run_fail bad-cmake-arg "$BUILD_ENGINE" \
  --name fixture --source "$FIXTURE" --cmake-source neo --cmake-arg FFMPEG=ON
run_fail missing-patch "$BUILD_ENGINE" \
  --name fixture --source "$FIXTURE" --cmake-source neo --patch "$TEST_TMP/nope.patch"

assert_vendor_clean
printf 'build-engine tests passed\n'
