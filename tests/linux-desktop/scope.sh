#!/bin/sh
# Entered as root only after creation of a disposable net/PID/mount scope.
# All application, browser, display and fixture processes run unprivileged.
set -eu
[ "$#" -eq 11 ] || exit 80
uid=$1; gid=$2; work=$3; target=$4; expected_net=$5; host_pid=$6; host_mnt=$7; artifact_sha=$8; driver_sha=$9
mode=${10}; native_driver_sha=${11}
[ "$mode" = ordinary ] || [ "$mode" = ordinary-a6-remainder ] || [ "$mode" = ordinary-a6-narrow-focus ] || [ "$mode" = ordinary-a6-motion ] || [ "$mode" = ordinary-a6-create-review ] || [ "$mode" = ordinary-create-observe ] || [ "$mode" = offline-diagnostic ] || [ "$mode" = offline-acceptance ] || exit 86
/usr/bin/python3 "$work/fixture/progress.py" "$work" shell-enter
if [ "$mode" = ordinary ] || [ "$mode" = ordinary-a6-remainder ] || [ "$mode" = ordinary-a6-narrow-focus ] || [ "$mode" = ordinary-a6-motion ] || [ "$mode" = ordinary-a6-create-review ] || [ "$mode" = ordinary-create-observe ]; then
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
mkdir /tmp/kar13-run
mount --bind "$work" /tmp/kar13-run
mount -t tmpfs -o mode=0755,nosuid,nodev tmpfs /run
mount -t tmpfs -o mode=0755,nosuid,nodev tmpfs /home
if [ -L /var/tmp ]; then [ "$(readlink -f /var/tmp)" = /tmp ] || exit 82; else mount -t tmpfs -o mode=1777,nosuid,nodev tmpfs /var/tmp; fi
# /var/run is normally a symlink to /run; any nonstandard layout is unqualified.
[ "$(readlink -f /var/run)" = /run ] || exit 81
mkdir -p /tmp/kar13-run/home /tmp/kar13-run/data /tmp/kar13-run/config /tmp/kar13-run/cache /tmp/kar13-run/runtime
chown "$uid:$gid" /tmp/kar13-run/home /tmp/kar13-run/data /tmp/kar13-run/config /tmp/kar13-run/cache /tmp/kar13-run/runtime
chmod 700 /tmp/kar13-run/home /tmp/kar13-run/data /tmp/kar13-run/config /tmp/kar13-run/cache /tmp/kar13-run/runtime
/usr/bin/python3 /tmp/kar13-run/fixture/progress.py /tmp/kar13-run mounts-ready
cd /tmp/kar13-run
/usr/bin/python3 /tmp/kar13-run/fixture/progress.py /tmp/kar13-run drop-attempt
exec setpriv --reuid "$uid" --regid "$gid" --clear-groups --no-new-privs --inh-caps=-all --ambient-caps=-all --bounding-set=-all \
  env -i PATH=/usr/local/bin:/usr/bin:/bin HOME=/tmp/kar13-run/home XDG_DATA_HOME=/tmp/kar13-run/data XDG_CONFIG_HOME=/tmp/kar13-run/config XDG_CACHE_HOME=/tmp/kar13-run/cache XDG_RUNTIME_DIR=/tmp/kar13-run/runtime \
  KAR13_ARTIFACT=/tmp/kar13-run/kareero KAR13_DRIVER=/tmp/kar13-run/tauri-driver KAR13_WORK=/tmp/kar13-run KAR13_TARGET="$target" KAR13_NET="$expected_net" KAR13_ARTIFACT_SHA="$artifact_sha" KAR13_DRIVER_SHA="$driver_sha" KAR13_A6_STATIC_ART=/tmp/kar13-run/vortex-static.png KAR13_A6_ANIMATED_ART=/tmp/kar13-run/vortex.png KAR13_MODE="$mode" KAR13_NATIVE_DRIVER_SHA="$native_driver_sha" \
  tini -- /bin/sh -c '/usr/bin/python3 /tmp/kar13-run/fixture/progress.py /tmp/kar13-run drop-ready || exit; dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24 -nolisten tcp" /bin/sh -c '\''/usr/bin/python3 /tmp/kar13-run/fixture/progress.py /tmp/kar13-run display-bind || exit; /usr/bin/python3 /tmp/kar13-run/fixture/progress.py /tmp/kar13-run display-ready || exit; openbox >/dev/null 2>&1 & wm=$!; "$@"; result=$?; /usr/bin/python3 /tmp/kar13-run/fixture/progress.py /tmp/kar13-run display-stop-attempt || exit; openbox --exit >/dev/null 2>&1; control=$?; wait "$wm"; wm_result=$?; if [ "$control" -ne 0 ] || [ "$wm_result" -ne 0 ]; then [ "$result" -ne 0 ] && exit "$result"; exit 88; fi; /usr/bin/python3 /tmp/kar13-run/fixture/progress.py /tmp/kar13-run display-wm-closed || exit; exit "$result"'\'' sh /tmp/kar13-run/node /tmp/kar13-run/fixture/isolated.mjs; result=$?; if ! /usr/bin/python3 /tmp/kar13-run/fixture/progress.py /tmp/kar13-run display-closed; then [ "$result" -ne 0 ] && exit "$result"; exit 89; fi; exit "$result"' sh
