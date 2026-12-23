#!/bin/bash
# Root entry solely inside the one disposable mount, net, PID and IPC scope.
set -Eeuo pipefail
umask 077
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
[[ $# == 8 && $(id -u) == 0 ]]
scope=$1; digest=$2; uid=$3; gid=$4
shift 4
host_mnt=$1; host_net=$2; host_pid=$3; host_ipc=$4
[[ $scope =~ ^/var/lib/kareero-saved-cv\.[A-Za-z0-9]{8}$ ]]
[[ $digest =~ ^[0-9a-f]{64}$ && $uid == 61001 && $gid == 61001 ]]
[[ $(stat -c '%u:%g:%a' -- "$scope") == 0:0:700 ]]
for namespace in mnt net pid ipc; do
  [[ $(stat -Lc %i "/proc/self/ns/$namespace") != "$1" ]]
  shift
done
# This initial /proc still belongs to the outer PID namespace. Retain the
# actual host-visible init privately so the outer caller can confirm its exit.
host_init= namespace_init=
while read -r field first last; do
  if [[ $field == NSpid: ]]; then
    host_init=$first
    namespace_init=$last
    break
  fi
done </proc/self/status
[[ $host_init =~ ^[0-9]+$ && $host_init != 1 && $namespace_init == 1 ]]
printf '%s\n' "$host_init" >"$scope/host-init"
# The parent supplies the host namespace identities again to the native check.
# Once chrooted, even an ordinary host-readable path is outside the fixture.
mount --make-rprivate /
jail=$scope/jail
fixed=$jail/kareero-cv-scope
[[ $(stat -c '%u:%g:%a' -- "$jail" "$fixed" "$fixed/helpers") == $'0:0:755\n0:0:755\n0:0:755' ]]
[[ $(stat -c '%u:%g:%a:%h' -- "$fixed/test-image") == 0:0:555:1 ]]
actual=$(sha256sum -- "$fixed/test-image")
[[ ${actual%% *} == "$digest" ]]

install -d -m 0755 "$jail/etc" "$jail/usr" "$jail/proc" "$jail/dev" "$jail/tmp" "$jail/run"
for path in bin sbin lib lib64; do
  [[ $(realpath "/$path") == "/usr/$path" ]]
  ln -s "usr/$path" "$jail/$path"
done
mount --bind /usr "$jail/usr"
mount -o remount,bind,ro,nosuid,nodev "$jail/usr"
mount -t proc -o nosuid,nodev,noexec proc "$jail/proc"
mount -t tmpfs -o mode=1777,nosuid,nodev,noexec,size=128m tmpfs "$jail/tmp"
mount -t tmpfs -o mode=0755,nosuid,nodev,noexec,size=16m tmpfs "$jail/run"
mount -t tmpfs -o mode=0755,nosuid,noexec,size=1m tmpfs "$jail/dev"
# Private device nodes only; no host devices, socket directories or services.
mknod -m 0666 "$jail/dev/null" c 1 3
mknod -m 0666 "$jail/dev/zero" c 1 5
mknod -m 0666 "$jail/dev/random" c 1 8
mknod -m 0666 "$jail/dev/urandom" c 1 9
ln -s /proc/self/fd "$jail/dev/fd"
install -d -o "$uid" -g "$gid" -m 0700 "$fixed/home" "$fixed/observation"

cat > "$jail/etc/passwd" <<EOF
root:x:0:0:root:/root:/usr/sbin/nologin
kareero-cv-fixture:x:$uid:$gid:fixture:/kareero-cv-scope/home:/usr/sbin/nologin
EOF
cat > "$jail/etc/group" <<EOF
root:x:0:
kareero-cv-fixture:x:$gid:
EOF
cat > "$jail/etc/nsswitch.conf" <<'EOF'
passwd: files
group: files
shadow: files
EOF
chmod 0644 "$jail/etc/passwd" "$jail/etc/group" "$jail/etc/nsswitch.conf"

# Bound native subprocesses and suppress cores and inherited input.
ulimit -c 0
ulimit -f 65536
ulimit -n 512
ulimit -u 128
exec </dev/null
exec /usr/sbin/chroot "$jail" /usr/bin/setpriv --reuid "$uid" --regid "$gid" --clear-groups \
  --no-new-privs --inh-caps=-all --ambient-caps=-all --bounding-set=-all \
  /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 LC_ALL=C.UTF-8 HOME=/kareero-cv-scope/home TMPDIR=/tmp \
  /usr/bin/python3 -B -E -s /kareero-cv-scope/helpers/native_scope.py "$uid" "$gid" "$digest" \
  "$host_mnt" "$host_net" "$host_pid" "$host_ipc"
