#!/usr/bin/env bash
# Enter one display and D-Bus session in an already isolated ordinary-user scope.
set -Eeuo pipefail
umask 077

[[ $(id -u) != 0 && -d ${XDG_RUNTIME_DIR:?} ]]
[[ ${DISPLAY:?} =~ ^:[0-9]{1,3}$ && -z ${DBUS_SESSION_BUS_ADDRESS:-} ]]
[[ ! -e "$XDG_RUNTIME_DIR/authority" ]]
export XAUTHORITY="$XDG_RUNTIME_DIR/authority"
export GDK_BACKEND=x11 GTK_MODULES=gail:atk-bridge NO_AT_BRIDGE=0 ACCESSIBILITY_ENABLED=1
touch "$XAUTHORITY"
cookie=$(python3 -c 'import secrets; print(secrets.token_hex(16))')
xauth -f "$XAUTHORITY" add "$DISPLAY" . "$cookie" >/dev/null

display=
manager=
finish() {
  local result=$?
  trap - EXIT
  for child in "$manager" "$display"; do
    if [[ -n "$child" ]]; then
      kill -TERM "$child" 2>/dev/null || true
      if ! wait "$child"; then result=1; fi
    fi
  done
  if [[ "$result" == 0 ]]; then
    printf '%s\n' WEBDRIVER_DISPLAY_CLOSED
  fi
  exit "$result"
}
trap finish EXIT

wait_for() {
  local attempt
  for attempt in {1..50}; do
    if "$@"; then return 0; fi
    sleep .1
  done
  return 1
}
ready_x() { timeout 1 xwininfo -root >/dev/null 2>&1; }
ready_wm() { timeout 1 xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | grep -q 'window id'; }

Xvfb "$DISPLAY" -auth "$XAUTHORITY" -screen 0 1280x900x24 -nolisten tcp >/dev/null 2>&1 &
display=$!
wait_for ready_x
openbox --sm-disable >/dev/null 2>&1 &
manager=$!
wait_for ready_wm

# D-Bus learns the display and X11 authentication from the session's initial environment.
dbus-run-session -- "$@"
