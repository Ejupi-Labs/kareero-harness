#!/bin/sh
# Entered as root only after creation of a disposable net/PID/mount scope.
# All application, browser, display and fixture processes run unprivileged.
set -eu
[ "$#" -eq 11 ] || exit 80
uid=$1; gid=$2; work=$3; target=$4; expected_net=$5; host_pid=$6; host_mnt=$7; artifact_sha=$8; driver_sha=$9
mode=${10}; native_driver_sha=${11}
[ "$mode" = ordinary ] || [ "$mode" = ordinary-remaining-display-checks ] || [ "$mode" = ordinary-narrow-focus ] || [ "$mode" = ordinary-entrance-preferences ] || [ "$mode" = ordinary-create-focus-review ] || [ "$mode" = ordinary-create-observe ] || [ "$mode" = offline-diagnostic ] || [ "$mode" = offline-acceptance ] || exit 86
/usr/bin/python3 "$work/fixture/progress.py" "$work" shell-enter
if [ "$mode" = ordinary ] || [ "$mode" = ordinary-remaining-display-checks ] || [ "$mode" = ordinary-narrow-focus ] || [ "$mode" = ordinary-entrance-preferences ] || [ "$mode" = ordinary-create-focus-review ] || [ "$mode" = ordinary-create-observe ]; then
  [ "$(readlink /proc/self/ns/net)" = "$expected_net" ] || exit 83
else
  [ "$(readlink /proc/self/ns/net)" != "$expected_net" ] || exit 83
  /usr/sbin/ip link set dev lo up
  expected_net=$(readlink /proc/self/ns/net)
fi
[ "$(readlink /proc/self/ns/pid)" != "$host_pid" ] || exit 84
[ "$(readlink /proc/self/ns/mnt)" != "$host_mnt" ] || exit 85
/usr/bin/python3 "$work/fixture/progress.py" "$work" namespaces-verified
mount --make-rprivate /
mount -t proc proc /proc
mount -t tmpfs -o mode=1777,nosuid,nodev tmpfs /tmp
mkdir /tmp/kareero-desktop-run
mount --bind "$work" /tmp/kareero-desktop-run
mount -t tmpfs -o mode=0755,nosuid,nodev tmpfs /run
mount -t tmpfs -o mode=0755,nosuid,nodev tmpfs /home
if [ -L /var/tmp ]; then [ "$(readlink -f /var/tmp)" = /tmp ] || exit 82; else mount -t tmpfs -o mode=1777,nosuid,nodev tmpfs /var/tmp; fi
# /var/run is normally a symlink to /run; any nonstandard layout is unqualified.
[ "$(readlink -f /var/run)" = /run ] || exit 81
mkdir -p /tmp/kareero-desktop-run/home /tmp/kareero-desktop-run/data /tmp/kareero-desktop-run/config /tmp/kareero-desktop-run/cache /tmp/kareero-desktop-run/runtime
chown "$uid:$gid" /tmp/kareero-desktop-run/home /tmp/kareero-desktop-run/data /tmp/kareero-desktop-run/config /tmp/kareero-desktop-run/cache /tmp/kareero-desktop-run/runtime
chmod 700 /tmp/kareero-desktop-run/home /tmp/kareero-desktop-run/data /tmp/kareero-desktop-run/config /tmp/kareero-desktop-run/cache /tmp/kareero-desktop-run/runtime
/usr/bin/python3 /tmp/kareero-desktop-run/fixture/progress.py /tmp/kareero-desktop-run mounts-ready
cd /tmp/kareero-desktop-run
/usr/bin/python3 /tmp/kareero-desktop-run/fixture/progress.py /tmp/kareero-desktop-run drop-attempt
exec setpriv --reuid "$uid" --regid "$gid" --clear-groups --no-new-privs --inh-caps=-all --ambient-caps=-all --bounding-set=-all \
  env -i PATH=/usr/local/bin:/usr/bin:/bin HOME=/tmp/kareero-desktop-run/home XDG_DATA_HOME=/tmp/kareero-desktop-run/data XDG_CONFIG_HOME=/tmp/kareero-desktop-run/config XDG_CACHE_HOME=/tmp/kareero-desktop-run/cache XDG_RUNTIME_DIR=/tmp/kareero-desktop-run/runtime \
  KAREERO_DESKTOP_BINARY=/tmp/kareero-desktop-run/kareero KAREERO_DESKTOP_DRIVER=/tmp/kareero-desktop-run/tauri-driver KAREERO_DESKTOP_WORK=/tmp/kareero-desktop-run KAREERO_DESKTOP_TARGET="$target" KAREERO_DESKTOP_NETWORK="$expected_net" KAREERO_DESKTOP_BINARY_SHA256="$artifact_sha" KAREERO_DESKTOP_DRIVER_SHA256="$driver_sha" KAREERO_ENTRANCE_STATIC_PATH=/tmp/kareero-desktop-run/vortex-static.png KAREERO_ENTRANCE_ANIMATION_PATH=/tmp/kareero-desktop-run/vortex.png KAREERO_DESKTOP_SCENARIO="$mode" KAREERO_WEBKIT_DRIVER_SHA256="$native_driver_sha" \
  tini -- /bin/sh -c '/usr/bin/python3 /tmp/kareero-desktop-run/fixture/progress.py /tmp/kareero-desktop-run drop-ready || exit; dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24 -nolisten tcp" /bin/sh -c '\''/usr/bin/python3 /tmp/kareero-desktop-run/fixture/progress.py /tmp/kareero-desktop-run display-bind || exit; /usr/bin/python3 /tmp/kareero-desktop-run/fixture/progress.py /tmp/kareero-desktop-run display-ready || exit; openbox >/dev/null 2>&1 & wm=$!; "$@"; result=$?; /usr/bin/python3 /tmp/kareero-desktop-run/fixture/progress.py /tmp/kareero-desktop-run display-stop-attempt || exit; openbox --exit >/dev/null 2>&1; control=$?; wait "$wm"; wm_result=$?; if [ "$control" -ne 0 ] || [ "$wm_result" -ne 0 ]; then [ "$result" -ne 0 ] && exit "$result"; exit 88; fi; /usr/bin/python3 /tmp/kareero-desktop-run/fixture/progress.py /tmp/kareero-desktop-run display-wm-closed || exit; exit "$result"'\'' sh /tmp/kareero-desktop-run/node /tmp/kareero-desktop-run/fixture/isolated.mjs; result=$?; if ! /usr/bin/python3 /tmp/kareero-desktop-run/fixture/progress.py /tmp/kareero-desktop-run display-closed; then [ "$result" -ne 0 ] && exit "$result"; exit 89; fi; exit "$result"' sh
