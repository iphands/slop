#!/bin/bash
# --- soft-disabled: this service is defined in mgmt/services.yaml ----------
# of the containers repo (/main/docker on noir), as `pkgcache`. Creating the
# container here bypasses that and fights its systemd unit. Kept as the
# reference the migration was checked against, and for rollback.
if [ "${FORCE_CREATE:-}" != "true" ]; then
    echo "create.sh: refusing to run — 'pkgcache' is managed by mgmt/services.yaml" >&2
    echo "  update:   cd /main/docker && mgmt/.venv/bin/python mgmt/main.py update pkgcache --start-after" >&2
    echo "  override: FORCE_CREATE=true bash $0" >&2
    exit 1
fi
# --------------------------------------------------------------------------

# Launch the pkgcache PROXY container on the host.
#
# /main/docker/cache/create.sh on the host is a symlink to this file.
#
#   ./create.sh
#
# Three host directories, one purpose each:
#   data/      nginx's package cache      (this container: rw)
#   logs/      the stats TSV access log   (this container: rw, stats: rw)
#   frontend/  the stats service scratch  (this container: not mounted)

# Resolve spec beside this script, so the same file works from the repo checkout
# and from /main/docker/cache on the host without editing a hardcoded path.
cd "$(dirname "$0")" || exit 1
# shellcheck source=spec disable=SC1091
source ./spec

# ---- provision the directories nginx needs ---------------------------------
# nginx will NOT create the log directory itself -- the access_log path contains
# a variable ($logdate), and a missing directory produces one error_log line per
# request plus zero stats. Both dirs must be owned by RUNAS.
mkdir -p "$ROOT"/data "$ROOT"/logs
chown -R "${RUNAS%%:*}:${RUNAS##*:}" "$ROOT"/data "$ROOT"/logs

# --detach
podman run -d --replace --name "$NAME" \
  --user "$RUNAS" \
  -p "0.0.0.0:${PORT}:8080" \
  -v "$ROOT"/data:/var/cache/nginx \
  -v "$ROOT"/logs:/logs \
  "$PULL"

# NOTE: the old  -e APP_UID=1000 -e APP_GID=1000  were no-ops -- the image never
# reads them; only --user has any effect. They are dropped here rather than kept
# as decoration. (APP_UID/APP_GID *are* meaningful to the repo's ./run script,
# which uses them host-side to chown the volume.)
