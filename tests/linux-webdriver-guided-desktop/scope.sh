#!/usr/bin/env bash
# The entry point is called within an owned PID/IPC/mount/network namespace.
set -Eeuo pipefail

profile=$1
uid=$2
gid=$3
verifier=$4
assets=$5
shift 5

mount --make-rprivate /
mount -t tmpfs -o mode=1777,nosuid,nodev tmpfs /tmp
mount -t tmpfs -o mode=0755,nosuid,nodev tmpfs /run
mount -t tmpfs -o mode=1777,nosuid,nodev tmpfs /dev/shm
install -d -m 1777 /tmp/.X11-unix
install -d -m 0700 -o "$uid" -g "$gid" /tmp/kareero-runtime
mount --bind "$assets" "$assets"
mount -o remount,bind,ro "$assets"
ip link set lo up
ip -6 addr flush dev lo

exec setpriv --reuid="$uid" --regid="$gid" --clear-groups --no-new-privs \
  --inh-caps=-all --ambient-caps=-all --bounding-set=-all \
  env -i HOME="$profile/h" XDG_DATA_HOME="$profile/d" XDG_CONFIG_HOME="$profile/c" \
  XDG_CACHE_HOME="$profile/k" XDG_STATE_HOME="$profile/s" XDG_RUNTIME_DIR=/tmp/kareero-runtime \
  DISPLAY=:79 PATH=/usr/bin:/bin LANG=C.UTF-8 LC_ALL=C.UTF-8 \
  PYTHONPATH="$verifier/../linux-guided-model" \
  tini -- /bin/bash "$verifier/display.sh" /usr/bin/python3 -B "$@"
