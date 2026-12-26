#!/usr/bin/env bash
set -euo pipefail

image=${1:?image digest required}
container=heavens
previous=$(podman inspect --format '{{.Image}}' "$container" 2>/dev/null || true)

# Pull before interrupting the currently running server.
podman pull "$image"

start() {
  podman run -d --name "$container" --restart always \
    -i -p 127.0.0.1:5173:3000 \
    --env-file "$HOME/.config/heavens/server.env" \
    "$1" --script scripts/normal.hvn
}

# The Dockerfile has no healthcheck; use the portal itself for readiness.
ready() {
  for _ in {1..30}; do
    if [[ $(podman inspect --format '{{.State.Running}}' "$container" 2>/dev/null) == true ]] \
      && curl --fail --silent http://127.0.0.1:5173/health >/dev/null; then
      return 0
    fi
    sleep 2
  done
  return 1
}

if podman container exists "$container"; then
  podman rm -f "$container" >/dev/null
fi
if start "$image" && ready; then
  echo "Deployment ready: $image"
  exit 0
fi

echo "Deployment failed; restoring previous image if available" >&2
podman logs "$container" >&2 || true
podman rm -f "$container" >/dev/null 2>&1 || true
if [[ -n "$previous" ]]; then
  if start "$previous" && ready; then
    echo "Previous image restored" >&2
  else
    echo "Previous image could not be restored" >&2
  fi
fi
exit 1
