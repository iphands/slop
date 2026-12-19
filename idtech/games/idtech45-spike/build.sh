#!/usr/bin/env bash
# shellcheck shell=bash

# Build the id Tech 4.5 startup-integration spike without modifying vendor/.
# The generic builder owns copying, patch validation, CMake configuration,
# and the build; this wrapper only supplies the spike-specific inputs.

set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "$SCRIPT_DIR/../.." && pwd)"

export IDTECH_BUILD_TMP="${IDTECH_BUILD_TMP:-${IDTECH_SPIKE_TMP:-/tmp/opencode}}"

exec "$PROJECT_ROOT/scripts/build-engine.sh" \
  --name idtech45-spike \
  --source "$PROJECT_ROOT/vendor/idtech45" \
  --cmake-source neo \
  --patch "$SCRIPT_DIR/patches/001-startup-smoke.patch" \
  --build-type Debug \
  --generator Ninja \
  --cxx-compiler clang++ \
  --jobs "${JOBS:-2}" \
  --cmake-arg -DFFMPEG=ON \
  --cmake-arg -DBINKDEC=OFF \
  --cmake-arg -DUSE_PRECOMPILED_HEADERS=OFF \
  --cmake-arg -DCOMPILE_COMMANDS=ON
