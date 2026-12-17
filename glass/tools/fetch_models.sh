#!/usr/bin/env bash
# Fetch the tracking models into models/ (gitignored), verified against sha256 pins.
#
#   tools/fetch_models.sh            # into <repo>/models
#   GLASS_MODELS=/path tools/fetch_models.sh
#
# Sources (all Apache-2.0; see context/plans/04_face_tracking.md Key Facts):
#   - face detector (BlazeFace, 256x256): Qualcomm AI Hub `mediapipe_face` ONNX export v0.69.0
#   - 478-point face landmarks (with iris): PINTO model zoo 410_FaceMeshV2 (MediaPipe Face
#     Landmarker v2 `face_landmarks_detector`)
#   - canonical face model: google-ai-edge/mediapipe face_geometry data
#
# Idempotent: files already present with the pinned hash are kept ("ok (cached)"). A present
# file with a different hash is an error — this script never overwrites it.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
dest=${GLASS_MODELS:-"$here/../models"}

QAI_URL=https://qaihub-public-assets.s3.us-west-2.amazonaws.com/qai-hub-models/models/mediapipe_face/releases/v0.69.0/mediapipe_face-onnx-float.zip
QAI_SHA=06ffe2fa298f66dda229e814614ea13225d68a7d716032e892791c5ef5210308
PINTO_URL=https://s3.ap-northeast-2.wasabisys.com/pinto-model-zoo/410_FaceMeshV2/resources.tar.gz
PINTO_SHA=bcbc0e7fc711b3d5504defcbfc1d47b39ba67591fb238018d65a3c4b1642e79d
CANON_URL=https://raw.githubusercontent.com/google-ai-edge/mediapipe/master/mediapipe/modules/face_geometry/data/canonical_face_model.obj

# file -> pinned sha256
declare -A PIN=(
  [face_detector.onnx]=d78285830ce163dda791e97239e3c25d40b770d895a896c01a7aa4d6b45d658b
  [face_detector.data]=b3be3dc416cc2935ecb89564601bdb47903bdc88b67ed2b1652ac606956442e3
  [face_landmarks_detector.onnx]=70fe4e14169ca084b03b8103077a4051296e07939a19c1fdfd1f18b3792b4048
  [canonical_face_model.obj]=8bac80443397e113f41a8b565ea72c59390bc031d9defab289dba7bc0c54e618
)

sha() { sha256sum "$1" | cut -d' ' -f1; }
need() { command -v "$1" >/dev/null || { echo "fetch_models: '$1' is required" >&2; exit 2; }; }
need curl; need sha256sum; need tar; need unzip

mkdir -p "$dest"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# 0 = present and correct, 1 = missing; exits on a present-but-different file.
check() {
  local f="$dest/$1"
  [[ -e "$f" ]] || return 1
  local got; got=$(sha "$f")
  if [[ "$got" != "${PIN[$1]}" ]]; then
    echo "fetch_models: $f exists but its sha256 is $got, expected ${PIN[$1]} — refusing to overwrite; move it away and rerun" >&2
    exit 1
  fi
}

download() { # url sha out
  curl -fsSL --retry 3 --max-time 600 "$1" -o "$3"
  local got; got=$(sha "$3")
  [[ "$got" == "$2" ]] || { echo "fetch_models: $1: sha256 $got, expected $2" >&2; exit 1; }
}

install_file() { # src name
  local got; got=$(sha "$1")
  [[ "$got" == "${PIN[$2]}" ]] || { echo "fetch_models: $2: sha256 $got, expected ${PIN[$2]}" >&2; exit 1; }
  install -m 0644 "$1" "$dest/$2"
  echo "ok (fetched) $2  $(stat -c %s "$dest/$2") B"
}

cached() { echo "ok (cached)  $1  $(stat -c %s "$dest/$1") B"; }

if check face_detector.onnx && check face_detector.data; then
  cached face_detector.onnx; cached face_detector.data
else
  download "$QAI_URL" "$QAI_SHA" "$tmp/qai.zip"
  unzip -q -o "$tmp/qai.zip" 'mediapipe_face-onnx-float/face_detector_onnx/*' -d "$tmp"
  # The .onnx refers to its weights as "face_detector.data" in the same directory.
  install_file "$tmp/mediapipe_face-onnx-float/face_detector_onnx/face_detector.onnx" face_detector.onnx
  install_file "$tmp/mediapipe_face-onnx-float/face_detector_onnx/face_detector.data" face_detector.data
fi

if check face_landmarks_detector.onnx; then
  cached face_landmarks_detector.onnx
else
  download "$PINTO_URL" "$PINTO_SHA" "$tmp/pinto.tgz"
  tar -xzf "$tmp/pinto.tgz" -C "$tmp" face_landmarks_detector_1x3x256x256.onnx
  install_file "$tmp/face_landmarks_detector_1x3x256x256.onnx" face_landmarks_detector.onnx
fi

if check canonical_face_model.obj; then
  cached canonical_face_model.obj
else
  # Pinned by file hash (upstream serves it from master; a change upstream fails loudly here).
  curl -fsSL --retry 3 "$CANON_URL" -o "$tmp/canonical_face_model.obj"
  install_file "$tmp/canonical_face_model.obj" canonical_face_model.obj
fi

echo "models in $(cd "$dest" && pwd)"
