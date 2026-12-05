#!/usr/bin/env bash
# Build the pinned source, then run one isolated observation.
set -Eeuo pipefail
umask 077

revision=6d5ab9f82c295ea286f0691b6e0643a9821450a4
tree=7db0d8b32de56055cad2be3d64076e479e0d7b29
model_sha=7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5
runtime_sha=cc646b1a1a03787ffa881695f78bdaea8c4031567042f37654e2fa8d7213ec65
model_revision=bc640142c66e1fdd12af0bd68f40445458f3869b
runtime=b12648
scope=$(mktemp -d /tmp/kg.XXXXXXXX)
[[ "$scope" =~ ^/tmp/kg\.[A-Za-z0-9]{8}$ ]]
phase=START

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
    printf '{"schema":"linux-guided-model-v1","outcome":"INCOMPLETE","phase":"%s","revision":"%s","tree":"%s"}\n' \
      "$phase" "$revision" "$tree"
  fi
  exit "$result"
}
trap finish EXIT
exec 2>"$scope/preflight.log"

[[ $(uname -m) == aarch64 && $(id -u) != 0 && ${GITHUB_RUN_ATTEMPT:-} == 1 ]]
verifier=$(realpath "$(dirname "$0")")
root=$(git -C "$verifier" rev-parse --show-toplevel)
[[ $(git -C "$root" rev-parse HEAD) == "${GITHUB_SHA:?}" ]]
[[ -z $(git -C "$root" status --porcelain --untracked-files=all) ]]
seeded=no
[[ ${GITHUB_EVENT_NAME:-} == workflow_dispatch ]]
[[ ${KAREERO_HISTORICAL_CHECK:-} == guided-arm64 || ${KAREERO_HISTORICAL_CHECK:-} == seeded-arm64 ]]
if [[ $KAREERO_HISTORICAL_CHECK == seeded-arm64 ]]; then
  phase=NATIVE_ORACLE
  [[ $# == 1 ]]
  oracle_sha=$(python3 -B "$verifier/native_gate.py" --check "$1")
  [[ "$oracle_sha" =~ ^[a-f0-9]{64}$ ]]
  seeded=yes
else
  [[ $# == 0 ]]
  oracle_sha=
fi

disk_at_least() {
  local available
  available=$(df -Pk -- "$scope" | awk 'NR==2 {print $4}')
  [[ "$available" =~ ^[0-9]+$ && "$available" -ge "$1" ]]
}

check_sha() {
  local observed
  observed=$(sha256sum -- "$2")
  [[ ${observed%% *} == "$1" ]]
}

download() {
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    --connect-timeout 15 --max-time 300 --retry 2 --output "$2" "$1"
}

phase=SOURCE
disk_at_least 9500000
git -C "$root" merge-base --is-ancestor "$revision" HEAD
git clone --shared --no-checkout -- "$root" "$scope/source" >/dev/null
git -C "$scope/source" checkout --detach "$revision" >/dev/null
[[ $(git -C "$scope/source" rev-parse 'HEAD^{tree}') == "$tree" ]]
[[ -z $(git -C "$scope/source" status --porcelain --untracked-files=all) ]]

phase=BUILD
export CARGO_TARGET_DIR="$scope/build"
export CARGO_BUILD_JOBS=3
python3 -B "$scope/source/tools/distribution/package_unix.py" \
  --product "$scope/source" --output "$scope/distribution" >"$scope/build.log" 2>&1
mapfile -t packages < <(find "$scope/distribution" -maxdepth 1 -type f -name 'Kareero-*-linux-aarch64-*.tar.gz')
[[ ${#packages[@]} == 1 ]]
if [[ "$seeded" == yes ]]; then
  phase=BUILD_SEED
  git clone --shared --no-checkout -- "$scope/source" "$scope/seed-source" >/dev/null
  git -C "$scope/seed-source" checkout --detach "$revision" >/dev/null
  [[ $(git -C "$scope/seed-source" rev-parse 'HEAD^{tree}') == "$tree" ]]
  python3 -B "$root/tests/linux-native-model/stage.py" "$scope/seed-source"
  (
    cd "$scope/seed-source"
    npm ci --no-audit --no-fund
    npm run build
    cargo build --manifest-path src-tauri/Cargo.toml --release --locked --bin kareero-native-guided-qualification
  ) >"$scope/build-seed.log" 2>&1
  install -m 0500 -- "$scope/build/release/kareero-native-guided-qualification" "$scope/seed"
fi
rm -rf -- "$scope/build"
unset CARGO_TARGET_DIR
[[ -z $(git -C "$scope/source" status --porcelain --untracked-files=all) ]]
mkdir "$scope/package" "$scope/runtime"
package_sha=$(sha256sum -- "${packages[0]}")
package_sha=${package_sha%% *}
tar --extract --gzip --no-same-owner --strip-components=1 --directory "$scope/package" --file "${packages[0]}"
[[ -f "$scope/package/release.json" ]]
disk_at_least 3100000
if [[ "$seeded" == yes ]]; then
  phase=SEEDED_PREFLIGHT
  seed_sha=$(sha256sum -- "$scope/seed")
  seed_sha=${seed_sha%% *}
  if ! bash "$verifier/seeded-preflight.sh" "$scope/source" "${packages[0]}" "$package_sha" \
      "$scope/seed" "$seed_sha" >"$scope/seeded-preflight.json"; then
    cat "$scope/seeded-preflight.json"
    exit 1
  fi
  cat "$scope/seeded-preflight.json"
fi

phase=DOWNLOAD
model_base="https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/$model_revision"
download "$model_base/LICENSE" "$scope/model-license"
check_sha 5de36594c10839788a8c589443a8ef9d8b8d17c65a1b5807206ae037fc36c6bd "$scope/model-license"
download "https://raw.githubusercontent.com/ggml-org/llama.cpp/$runtime/LICENSE" "$scope/runtime-license"
check_sha 94f29bbed6a22c35b992c5c6ebf0e7c92f13b836b90f36f461c9cf2f0f1d010d "$scope/runtime-license"
download "https://github.com/ggml-org/llama.cpp/releases/download/$runtime/llama-$runtime-bin-ubuntu-arm64.tar.gz" "$scope/runtime.tar.gz"
[[ $(stat -c %s "$scope/runtime.tar.gz") == 18812635 ]]
check_sha "$runtime_sha" "$scope/runtime.tar.gz"
tar --extract --gzip --no-same-owner --directory "$scope/runtime" --file "$scope/runtime.tar.gz"
mapfile -t servers < <(find "$scope/runtime" -type f -name llama-server)
[[ ${#servers[@]} == 1 && -x "${servers[0]}" ]]
download "$model_base/Qwen3-4B-Q4_K_M.gguf" "$scope/model.gguf"
[[ $(stat -c %s "$scope/model.gguf") == 2497280256 ]]
check_sha "$model_sha" "$scope/model.gguf"

phase=NAMESPACE
mkdir "$scope/home" "$scope/data" "$scope/config" "$scope/cache" "$scope/state" "$scope/r"
outer=$(stat -Lc %i /proc/self/ns/net)
occupied=$(ss -H -ltn '( sport = :39372 or sport = :39373 )')
[[ -z "$occupied" ]]
if sudo -n unshare --net --pid --fork --kill-child --mount-proc --ipc --mount --propagation private \
    bash -euc '
      ip link set lo up
      ip -6 addr flush dev lo
      driver_args=()
      if [[ "$8" == yes ]]; then
        driver_args=(--seed-probe "$3/seed" --seeded-preflight "$3/seeded-preflight.json")
      fi
      exec setpriv --reuid="$1" --regid="$2" --clear-groups --no-new-privs \
        --bounding-set=-all --inh-caps=-all --ambient-caps=-all \
        env -i HOME="$3/home" XDG_DATA_HOME="$3/data" XDG_CONFIG_HOME="$3/config" \
        XDG_CACHE_HOME="$3/cache" XDG_STATE_HOME="$3/state" XDG_RUNTIME_DIR="$3/r" \
        PATH=/usr/local/bin:/usr/bin:/bin LANG=C.UTF-8 LC_ALL=C.UTF-8 \
        LD_LIBRARY_PATH="$6" PYTHONDONTWRITEBYTECODE=1 \
        tini -- dbus-run-session -- /usr/bin/python3 -B "$4/run.py" --scope "$3" --source "$3/source" \
        --package "$3/package" --server "$5" --model "$3/model.gguf" --outer "$7" "${driver_args[@]}"
    ' -- "$(id -u)" "$(id -g)" "$scope" "$verifier" "${servers[0]}" "$(dirname "${servers[0]}")" "$outer" "$seeded" \
    >"$scope/scope.log" 2>&1; then
  status=0
else
  status=$?
fi
if ! occupied=$(ss -H -ltn '( sport = :39372 or sport = :39373 )') || [[ -n "$occupied" ]]; then
  status=1
fi
if [[ -f "$scope/result.json" ]]; then
  if python3 -B - "$scope/result.json" "$package_sha" "$status" "$oracle_sha" <<'PY'
import json
from pathlib import Path
import sys

path = Path(sys.argv[1])
result = json.loads(path.read_bytes())
result["archiveSha256"] = sys.argv[2]
result["scopeExit"] = "ZERO" if sys.argv[3] == "0" else "NONZERO"
if sys.argv[4]:
    result["nativeOracleSha256"] = sys.argv[4]
if sys.argv[3] != "0" and result["outcome"] == "PASS":
    result["phase"] = "SCOPE_EXIT"
    result["outcome"] = "INCOMPLETE"
path.write_text(json.dumps(result, sort_keys=True, separators=(",", ":")) + "\n")
raise SystemExit(0 if result["outcome"] == "PASS" else 1)
PY
  then
    exit "$status"
  fi
fi
exit 1
