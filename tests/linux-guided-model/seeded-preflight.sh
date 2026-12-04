#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

revision=6d5ab9f82c295ea286f0691b6e0643a9821450a4
tree=7db0d8b32de56055cad2be3d64076e479e0d7b29
[[ $# == 5 && $(uname -m) == aarch64 && $(id -u) != 0 ]]
source=$(realpath -e -- "$1")
archive=$(realpath -e -- "$2")
archive_sha=$3
probe=$(realpath -e -- "$4")
probe_sha=$5
[[ -f "$archive" && -f "$probe" && "$archive_sha" =~ ^[a-f0-9]{64}$ && "$probe_sha" =~ ^[a-f0-9]{64}$ ]]
[[ $(git -C "$source" rev-parse HEAD) == "$revision" ]]
[[ $(git -C "$source" rev-parse 'HEAD^{tree}') == "$tree" ]]
[[ -z $(git -C "$source" status --porcelain --untracked-files=all) ]]
verifier=$(realpath "$(dirname "$0")")
scope=$(mktemp -d /tmp/kgs.XXXXXXXX)
[[ "$scope" =~ ^/tmp/kgs\.[A-Za-z0-9]{8}$ ]]
phase=ARCHIVE

finish() {
  local result=$? receipt=
  trap - EXIT
  if [[ -s "$scope/result.json" ]] && ! receipt=$(cat "$scope/result.json"); then
    phase=RECEIPT
    receipt=
    result=1
  fi
  if ! rm -rf -- "$scope" || [[ -e "$scope" ]]; then
    phase=CLEANUP
    receipt=
    result=1
  fi
  if [[ -n "$receipt" ]]; then
    printf '%s\n' "$receipt"
  else
    printf '{"schema":"linux-guided-seeded-preflight-v1","outcome":"INCOMPLETE","phase":"%s","revision":"%s","tree":"%s","syntheticTransport":true}\n' \
      "$phase" "$revision" "$tree"
  fi
  exit "$result"
}
trap finish EXIT
exec 2>"$scope/preflight.log"

mkdir "$scope/package" "$scope/home" "$scope/data" "$scope/config" "$scope/cache" "$scope/state" "$scope/r"
install -m 0400 -- "$archive" "$scope/archive"
install -m 0500 -- "$probe" "$scope/seed"
actual_archive=$(sha256sum -- "$scope/archive")
actual_probe=$(sha256sum -- "$scope/seed")
[[ ${actual_archive%% *} == "$archive_sha" && ${actual_probe%% *} == "$probe_sha" ]]
tar --extract --gzip --no-same-owner --strip-components=1 --directory "$scope/package" --file "$scope/archive"
[[ -f "$scope/package/release.json" ]]

phase=NAMESPACE
outer=$(stat -Lc %i /proc/self/ns/net)
occupied=$(ss -H -ltn '( sport = :39372 or sport = :39373 )')
[[ -z "$occupied" ]]
if sudo -n unshare --net --pid --fork --kill-child --mount-proc --ipc --mount --propagation private \
    bash -euc '
      ip link set lo up
      ip -6 addr flush dev lo
      exec setpriv --reuid="$1" --regid="$2" --clear-groups --no-new-privs \
        --bounding-set=-all --inh-caps=-all --ambient-caps=-all \
        env -i HOME="$3/home" XDG_DATA_HOME="$3/data" XDG_CONFIG_HOME="$3/config" \
        XDG_CACHE_HOME="$3/cache" XDG_STATE_HOME="$3/state" XDG_RUNTIME_DIR="$3/r" \
        PATH=/usr/local/bin:/usr/bin:/bin LANG=C.UTF-8 LC_ALL=C.UTF-8 PYTHONDONTWRITEBYTECODE=1 \
        tini -- dbus-run-session -- /usr/bin/python3 -B "$4/seeded_preflight.py" --scope "$3" \
        --package "$3/package" --probe "$3/seed" --outer "$5"
    ' -- "$(id -u)" "$(id -g)" "$scope" "$verifier" "$outer" >"$scope/scope.log" 2>&1; then
  status=0
else
  status=$?
fi
if ! occupied=$(ss -H -ltn '( sport = :39372 or sport = :39373 )') || [[ -n "$occupied" ]]; then
  status=1
fi
[[ -f "$scope/result.json" ]]
python3 -B - "$scope/result.json" "$archive_sha" "$status" <<'PY'
import json
from pathlib import Path
import sys

path = Path(sys.argv[1])
result = json.loads(path.read_bytes())
result["archiveSha256"] = sys.argv[2]
result["scopeExit"] = "ZERO" if sys.argv[3] == "0" else "NONZERO"
if sys.argv[3] != "0" and result["outcome"] == "PASS":
    result.update(phase="SCOPE_EXIT", outcome="INCOMPLETE")
path.write_text(json.dumps(result, sort_keys=True, separators=(",", ":")) + "\n")
raise SystemExit(0 if result["outcome"] == "PASS" else 1)
PY
