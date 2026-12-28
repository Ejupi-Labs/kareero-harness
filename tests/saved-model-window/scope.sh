#!/bin/bash
# The caller creates a new mount, network, IPC, hostname and PID namespace.
# No user storage, runner service or other display survives the root change.
set -Eeuo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C
umask 077
stage=31
trap 'exit "$stage"' ERR
[[ $$ == 1 && $EUID == 0 && $# == 6 ]]
files=$1
app=$2
case_root=$3
shift 3
[[ $files == /* && $app == /* && $case_root == /* ]]
[[ $1 == before || $1 == current ]]
[[ $2 == light || $2 == doubled-dark ]]
[[ $1 == before && $3 == original || $1 == current && ( $3 =~ ^(matched|departure)$ || $2 == light && $3 =~ ^(absent|foreign|unsupported)$ ) ]]
[[ -d $case_root/root && ! -L $case_root/root && -z $(ls -A "$case_root/root") ]]
[[ -d $case_root/result && ! -L $case_root/result && -z $(ls -A "$case_root/result") ]]
[[ $(awk 'NR>2{print $1}' /proc/net/dev) == lo: ]]
hostname reader
stage=32
mount -t tmpfs -o size=768M,nosuid,nodev,mode=755 tmpfs "$case_root/root"
mount --make-private "$case_root/root"
cd "$case_root/root"
install -d -m755 etc etc/dbus-1 run var/cache var/lib/dbus var/lib/xkb dev proc sys visit
stage=43
# These directories belong to this mount namespace. No host system tree is visible.
mount -t tmpfs -o size=1M,mode=555,nosuid,nodev,noexec tmpfs sys
install -d -m555 sys/block sys/bus sys/class sys/dev sys/devices
mount -o remount,ro,nosuid,nodev,noexec tmpfs sys
# The standard sandbox device list includes a controlling terminal entry.
# No user has access and the visit root has the nodev mount flag.
mknod -m 000 dev/tty c 5 0
stage=32
install -d -m1777 tmp tmp/.X11-unix dev/shm
mount -t tmpfs -o size=192M,nosuid,nodev,noexec,mode=1777 tmpfs dev/shm
mount -t proc -o nosuid,nodev,noexec proc proc
for node in null zero random urandom full; do
    touch "dev/$node"
    mount --bind "/dev/$node" "dev/$node"
done
ln -s /proc/self/fd dev/fd
for i in 0 1 2; do
    case $i in 0) channel=stdin ;; 1) channel=stdout ;; 2) channel=stderr ;; esac
    ln -s "/proc/self/fd/$i" "dev/$channel"
done
ln -s usr/bin bin
ln -s usr/sbin sbin
ln -s usr/lib lib
ln -s usr/lib64 lib64
stage=33
immutable() {
    install -d -m755 "$2"
    mount --bind "$1" "$2"
    mount -o remount,bind,ro,nosuid,nodev "$2"
}
immutable /usr usr
immutable /etc/fonts etc/fonts
immutable /var/cache/fontconfig var/cache/fontconfig
immutable "$files" visit/check
immutable "$app" visit/app
install -m0444 /etc/ld.so.cache etc/ld.so.cache
install -m0444 /usr/lib/os-release etc/os-release
ln -s /usr/share/zoneinfo/UTC etc/localtime
stage=34
# All identity and session files are created for this one visit.
install -d -m700 -o61004 -g61004 visit/run visit/home
install -d -m755 visit/activation visit/result
printf '%s\n' 'root:x:0:0:Root:/root:/bin/false' 'reader:x:61004:61004:Reader:/visit/home:/bin/bash' >etc/passwd
printf '%s\n' 'root:x:0:' 'reader:x:61004:' >etc/group
printf '%s\n' 'passwd: files' 'group: files' 'hosts: files' >etc/nsswitch.conf
printf '%s\n' '127.0.0.1 localhost reader' >etc/hosts
dbus-uuidgen >etc/machine-id
ln -s /etc/machine-id var/lib/dbus/machine-id
install -m0444 usr/share/dbus-1/services/org.a11y.Bus.service visit/activation/org.a11y.Bus.service
cat >etc/dbus-1/viewer.conf <<'BUS'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path=/visit/run/bus</listen>
  <auth>EXTERNAL</auth>
  <servicedir>/visit/activation</servicedir>
  <policy context="default">
    <deny user="*"/>
    <allow user="reader"/>
  </policy>
  <policy user="reader">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="org.a11y.Bus"/>
  </policy>
</busconfig>
BUS
printf '%s\n' '<openbox_config xmlns="http://openbox.org/3.4/rc">' \
    '<desktops><number>1</number></desktops>' \
    '<focus><focusNew>yes</focusNew><followMouse>no</followMouse></focus>' \
    '</openbox_config>' >visit/openbox.xml
chmod 0444 etc/{passwd,group,nsswitch.conf,hosts,machine-id} etc/dbus-1/viewer.conf visit/openbox.xml
stage=35
owner=$(stat -c '%u' "$case_root/result")
[[ $owner -ge 1000 && $owner -ne 61004 ]]
# The viewer may create only the report and frames. Only the outer reviewer
# receives read permission, and it reads nothing until namespace retirement.
setfacl -m "u:61004:rwx,d:u:$owner:r--,d:m::r--,d:g::---,d:o::---" "$case_root/result"
install -o61004 -g61004 -m0600 /dev/null "$case_root/result/status"
setfacl -m "u:$owner:r--" "$case_root/result/status"
mount --bind "$case_root/result" visit/result
mount -o remount,bind,nosuid,nodev,noexec visit/result
stage=36
ulimit -c 0
ulimit -u 512
ulimit -n 4096
mkdir -m700 previous-root
pivot_root . previous-root
cd /
umount -l /previous-root
rmdir /previous-root
stage=37
/usr/bin/setpriv --reuid=61004 --regid=61004 --clear-groups \
    --bounding-set=-all --inh-caps=-all --ambient-caps=-all --no-new-privs \
    /usr/bin/env -i PATH=/usr/bin:/bin HOME=/visit/home USER=reader LOGNAME=reader LANG=C.UTF-8 LC_ALL=C.UTF-8 TZ=UTC \
    DISPLAY=:86 XAUTHORITY=/visit/home/display.auth XDG_RUNTIME_DIR=/visit/run \
    GDK_BACKEND=x11 GSETTINGS_BACKEND=memory XDG_CONFIG_HOME=/visit/home/.config XDG_CACHE_HOME=/visit/home/.cache \
    /usr/bin/dbus-run-session --dbus-daemon=/usr/bin/dbus-daemon --config-file=/etc/dbus-1/viewer.conf \
    -- /usr/bin/bash /visit/check/display.sh "$@" || exit $?
