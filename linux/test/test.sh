#!/bin/bash
# Installs linux/dist/ad150-linux-x64.tar.gz as a user would, in a container with systemd, and tries it
# in Chrome, Edge and Chromium; then the same without systemd. Then both again with the package,
# linux/dist/ad150_VERSION_amd64.deb. Needs Docker and the internet, and build.sh to have run.
#   linux/test/test.sh [systemd|plain|deb-systemd|deb-plain]...
# The container gets two things that Docker does not give by default: its own part of the cgroups, for
# systemd, and new namespaces, for the browsers' sandbox (see the Dockerfile).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
docker build --quiet -t ad150-linux-desktop "$here"
rules=$(mktemp)
trap 'rm -f "${rules:?}"' EXIT
docker run --rm --name ad150-linux-rules ad150-linux-desktop cat /seccomp.json >"$rules"
[[ $# -gt 0 ]] || set -- systemd plain deb-systemd deb-plain
for kind in "$@"; do
  printf '\n######## %s\n' "$kind"
  name=ad150-linux-test-$kind
  options=(--rm --detach --name "$name" --cpus 16 --memory 16g --shm-size 1g --security-opt "seccomp=$rules" -v "$root:/src:ro")
  if [[ $kind == *systemd ]]; then
    docker run "${options[@]}" --cgroupns private --security-opt writable-cgroups=true --tmpfs /run --tmpfs /run/lock ad150-linux-desktop
  else
    docker run "${options[@]}" ad150-linux-desktop sleep infinity
  fi
  trap 'docker stop --time 5 "$name" >/dev/null; rm -f "${rules:?}"' EXIT
  if [[ $kind == *systemd ]]; then
    docker exec "$name" bash -c 'until loginctl enable-linger tester 2>/dev/null; do sleep 0.2; done; until [ -S /run/user/1000/bus ]; do sleep 0.2; done'
  fi
  if [[ $kind == deb-* ]]; then
    docker exec "$name" bash /src/linux/test/deb.sh "${kind#deb-}"
  else
    docker exec --user tester --env HOME=/home/tester --workdir /home/tester "$name" bash /src/linux/test/inside.sh "$kind"
  fi
  docker stop --time 5 "$name" >/dev/null
  trap 'rm -f "${rules:?}"' EXIT
done
