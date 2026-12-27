#!/bin/bash
set -Eeuo pipefail
stage=38
trap 'exit "$stage"' ERR
umask 077
cd /visit
[[ $(id -u) == 61004 && $(id -g) == 61004 && $DISPLAY == :86 ]]
[[ $DBUS_SESSION_BUS_ADDRESS =~ ^unix:path=/visit/run/bus(,guid=[0-9a-f]{32})?$ ]]
[[ -S /visit/run/bus && -O /visit/run/bus ]]
timeout 4 /usr/bin/dbus-send --session --type=method_call --print-reply --reply-timeout=2000 \
    --dest=org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus.ListNames >/dev/null
/usr/bin/python3 -ISB - <<'PY'
from pathlib import Path
import socket
settings = dict(item.split(':', 1) for item in Path('/proc/self/status').read_text().splitlines() if ':' in item)
if (socket.if_nameindex() != [(1, 'lo')] or settings['NoNewPrivs'].strip() != '1' or
        any(int(settings[field], 16) for field in ('CapAmb', 'CapBnd', 'CapEff', 'CapInh', 'CapPrm'))):
    raise SystemExit(1)
PY
test -r app/index.html
test -r check/peer.js
test -x /usr/bin/bwrap
test -x /usr/bin/xdg-dbus-proxy
test -w result/status
mkdir -p -m700 "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$HOME/.local"
stage=44
/usr/bin/python3 -ISB - <<'CHECK'
import sys
sys.path.insert(0, '/visit/check')
from window import renderer_filesystems
renderer_filesystems()
CHECK
stage=45
/usr/bin/python3 -ISB - <<'CHECK'
import sys
sys.path.insert(0, '/visit/check')
from window import sandbox_probe
sandbox_probe()
CHECK
stage=39
xauth -f "$XAUTHORITY" add "$DISPLAY" . "$(mcookie)"
Xvfb "$DISPLAY" -auth "$XAUTHORITY" -nolisten tcp -screen 0 1280x900x24 -noreset &
server=$!
manager=
finish() {
    if [[ -n $manager ]]; then kill "$manager" 2>/dev/null || true; wait "$manager" || true; fi
    kill "$server" 2>/dev/null || true
    wait "$server" || true
}
trap finish EXIT
for i in {1..100}; do if xdpyinfo >/dev/null 2>&1; then break; fi; sleep 0.05; done
xdpyinfo >/dev/null
stage=40
openbox --config-file /visit/openbox.xml --sm-disable &
manager=$!
ready() {
    local property id pattern='^_NET_SUPPORTING_WM_CHECK\(WINDOW\): window id # (0x[0-9a-f]+)$'
    property=$(xprop -root _NET_SUPPORTING_WM_CHECK) || return 1
    [[ $property =~ $pattern ]] || return 1
    id=${BASH_REMATCH[1]}
    [[ $id != 0x0 && $(xprop -id "$id" _NET_SUPPORTING_WM_CHECK) == "$property" ]] || return 1
    [[ $(xprop -id "$id" _NET_WM_NAME) == '_NET_WM_NAME(UTF8_STRING) = "Openbox"' ]] || return 1
    kill -0 "$server" "$manager"
}
for i in {1..100}; do if ready; then break; fi; sleep 0.05; done
ready
stage=57
# Python wait status distinguishes a signal from a positive exit of the same
# numeric shell form. The viewer itself writes only its fixed status receipt.
/usr/bin/python3 -ISB - "$@" <<'PYTHON' || exit $?
import signal
import subprocess
import sys

try:
    code = subprocess.run(
        ('/usr/bin/python3', '-Bs', '/visit/check/window.py', *sys.argv[1:]),
        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    ).returncode
except OSError:
    sys.exit(57)
signals = {signal.SIGABRT: 51, signal.SIGTRAP: 52, signal.SIGSEGV: 53,
           signal.SIGKILL: 54, signal.SIGTERM: 55}
sys.exit(signals.get(-code, 56) if code < 0 else {0: 0, 1: 41}.get(code, 57))
PYTHON
stage=42
ready
