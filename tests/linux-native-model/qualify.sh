#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

revision=6d5ab9f82c295ea286f0691b6e0643a9821450a4
tree=7db0d8b32de56055cad2be3d64076e479e0d7b29
scope=$(mktemp -d /tmp/kn.XXXXXXXX)
[[ "$scope" =~ ^/tmp/kn\.[A-Za-z0-9]{8}$ ]]
phase=START
finish() {
  local result=$?
  trap - EXIT
  if [[ -s "$scope/result.json" ]]; then
    cat "$scope/result.json"
  else
    printf '{"schema":"linux-native-model-v1","outcome":"INCOMPLETE","phase":"%s","revision":"%s","tree":"%s"}\n' \
      "$phase" "$revision" "$tree"
  fi
  rm -rf -- "$scope"
  exit "$result"
}
trap finish EXIT
exec 2>"$scope/preflight.log"

[[ $(uname -m) == aarch64 && $(id -u) != 0 && ${GITHUB_RUN_ATTEMPT:-} == 1 ]]
verifier=$(realpath "$(dirname "$0")")
root=$(git -C "$verifier" rev-parse --show-toplevel)
[[ $(git -C "$root" rev-parse HEAD) == "${GITHUB_SHA:?}" ]]
[[ -z $(git -C "$root" status --porcelain --untracked-files=all) ]]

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
python3 -B "$verifier/stage.py" "$scope/source"
probe_sha=$(sha256sum -- "$scope/source/src-tauri/src/goal_agent/qualification.rs")
probe_sha=${probe_sha%% *}

phase=BUILD
export CARGO_TARGET_DIR="$scope/build"
export CARGO_BUILD_JOBS=3
(
  cd "$scope/source"
  npm ci --no-audit --no-fund
  npm run build
  cargo build --manifest-path src-tauri/Cargo.toml --release --locked --bin kareero-native-guided-qualification
) >"$scope/build.log" 2>&1
install -m 0500 "$scope/build/release/kareero-native-guided-qualification" "$scope/probe"
rm -rf -- "$scope/build"
unset CARGO_TARGET_DIR
disk_at_least 3100000

phase=DOWNLOAD
model_base=https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/bc640142c66e1fdd12af0bd68f40445458f3869b
runtime=b12648
download "$model_base/LICENSE" "$scope/model-license"
check_sha 5de36594c10839788a8c589443a8ef9d8b8d17c65a1b5807206ae037fc36c6bd "$scope/model-license"
download "https://raw.githubusercontent.com/ggml-org/llama.cpp/$runtime/LICENSE" "$scope/runtime-license"
check_sha 94f29bbed6a22c35b992c5c6ebf0e7c92f13b836b90f36f461c9cf2f0f1d010d "$scope/runtime-license"
download "https://github.com/ggml-org/llama.cpp/releases/download/$runtime/llama-$runtime-bin-ubuntu-arm64.tar.gz" "$scope/runtime.tar.gz"
[[ $(stat -c %s "$scope/runtime.tar.gz") == 18812635 ]]
check_sha cc646b1a1a03787ffa881695f78bdaea8c4031567042f37654e2fa8d7213ec65 "$scope/runtime.tar.gz"
mkdir "$scope/runtime"
tar --extract --gzip --no-same-owner --directory "$scope/runtime" --file "$scope/runtime.tar.gz"
mapfile -t servers < <(find "$scope/runtime" -type f -name llama-server)
[[ ${#servers[@]} == 1 && -x "${servers[0]}" ]]
download "$model_base/Qwen3-4B-Q4_K_M.gguf" "$scope/model.gguf"
[[ $(stat -c %s "$scope/model.gguf") == 2497280256 ]]
check_sha 7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5 "$scope/model.gguf"

phase=NAMESPACE
mkdir "$scope/home"
outer=$(stat -Lc %i /proc/self/ns/net)
occupied=$(ss -H -ltn '( sport = :39372 or sport = :39373 )')
[[ -z "$occupied" ]]
if sudo -n unshare --net --pid --fork --kill-child --mount-proc --ipc --mount --propagation private \
    bash -euc '
      ip link set lo up
      ip -6 addr flush dev lo
      exec setpriv --reuid="$1" --regid="$2" --clear-groups --no-new-privs \
        --bounding-set=-all --inh-caps=-all --ambient-caps=-all \
        env -i HOME="$3/home" PATH=/usr/local/bin:/usr/bin:/bin LANG=C.UTF-8 LC_ALL=C.UTF-8 \
        LD_LIBRARY_PATH="$6" PYTHONDONTWRITEBYTECODE=1 \
        tini -- /usr/bin/python3 -B "$4/observe.py" --scope "$3" --probe "$3/probe" \
        --server "$5" --model "$3/model.gguf" --outer "$7"
    ' -- "$(id -u)" "$(id -g)" "$scope" "$verifier" "${servers[0]}" "$(dirname "${servers[0]}")" "$outer" \
    >"$scope/scope.log" 2>&1; then
  status=0
else
  status=$?
fi
if ! occupied=$(ss -H -ltn '( sport = :39372 or sport = :39373 )') || [[ -n "$occupied" ]]; then
  status=1
fi
if [[ -f "$scope/result.json" ]]; then
  if python3 -B - "$scope/result.json" "$probe_sha" "$status" <<'PY'
import json
from pathlib import Path
import sys

path = Path(sys.argv[1])
result = json.loads(path.read_bytes())
result["probeSourceSha256"] = sys.argv[2]
result["scopeExit"] = "ZERO" if sys.argv[3] == "0" else "NONZERO"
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
