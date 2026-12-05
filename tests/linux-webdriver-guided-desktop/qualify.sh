#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

revision=6d5ab9f82c295ea286f0691b6e0643a9821450a4
tree=7db0d8b32de56055cad2be3d64076e479e0d7b29
native_sha=8f7770ae306427eacb4b677199758ac6333ee73117630d6c1e72c29dfee7743a
webkit_sha=1ea3a04e7ba00893d151465847e75dde764798f03ee73beeec063fdec58394fb
runtime_sha=646653127f3638e979b08eb6711b73dd005f253901ce5b2268d05aedc307d8e1
runtime_elf_sha=4e4217529360c130f694c058d999f3e73ab2800ea922e15e3f98bd935279ed9c
model_sha=7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5
verifier=$(realpath "$(dirname "$0")")
root=$(git -C "$verifier" rev-parse --show-toplevel)
registry=$(realpath -e "${RUNNER_TEMP:?}")/kareero-webdriver-scope
action=${1:?}
shift
phase=START
registered=no

owned_scope() {
  [[ "$scope" =~ ^/var/tmp/kg\.[A-Za-z0-9]{8}$ && -d "$scope" && ! -L "$scope" && -O "$scope" ]]
}

read_scope() {
  [[ -f "$registry" && ! -L "$registry" && -O "$registry" ]]
  mapfile -t paths < "$registry"
  [[ ${#paths[@]} == 1 ]]
  scope=${paths[0]}
  [[ "$scope" =~ ^/var/tmp/kg\.[A-Za-z0-9]{8}$ ]]
  if [[ "$action" != cleanup || -e "$scope" || -L "$scope" ]]; then owned_scope; fi
  registered=yes
}

remove_scope() {
  if [[ -e "$scope" || -L "$scope" ]]; then
    owned_scope && rm -rf -- "$scope" && [[ ! -e "$scope" && ! -L "$scope" ]] || return 1
  fi
  if [[ "$registered" == yes ]]; then rm -- "$registry" || return 1; fi
}

if [[ "$action" == cleanup ]]; then
  [[ $# == 0 ]]
  if [[ -e "$registry" || -L "$registry" ]]; then
    read_scope
    remove_scope
  fi
  printf '%s\n' WEBDRIVER_SCOPE_CLOSED
  exit 0
fi

[[ $# == 1 ]]
case "$action" in
  build) scope=$(mktemp -d /var/tmp/kg.XXXXXXXX); owned_scope ;;
  observe) read_scope ;;
  *) exit 2 ;;
esac

finish() {
  local result=$? interface= live=
  trap - EXIT
  if [[ -s "$scope/interface.receipt" ]]; then interface=$(cat "$scope/interface.receipt"); fi
  if [[ -s "$scope/live.receipt" ]]; then live=$(cat "$scope/live.receipt"); fi
  if [[ "$action" != build ]] || (( result != 0 )); then
    if ! remove_scope; then
      phase=CLEANUP
      result=1
    fi
  fi
  if [[ -n "$interface" ]]; then printf '%s\n' "$interface"; fi
  if [[ -n "$live" ]]; then printf '%s\n' "$live"; fi
  if (( result != 0 )); then
    printf '{"schema":"linux-guided-webdriver-job-v1","outcome":"INCOMPLETE","phase":"%s","revision":"%s","tree":"%s"}\n' \
      "$phase" "$revision" "$tree"
  fi
  exit "$result"
}
trap finish EXIT
if [[ "$action" == build ]]; then
  (set -o noclobber; printf '%s\n' "$scope" > "$registry")
  registered=yes
fi
exec 2>"$scope/$action.log"

[[ $(uname -m) == x86_64 && $(id -u) != 0 && ${GITHUB_RUN_ATTEMPT:-} == 1 ]]
grep -qx 'ID=ubuntu' /etc/os-release
grep -qx 'VERSION_ID="26.04"' /etc/os-release
[[ ${GITHUB_EVENT_NAME:-} == workflow_dispatch && ${KAREERO_HISTORICAL_CHECK:-} == webdriver-x64 ]]
[[ $(git -C "$root" rev-parse HEAD) == "${GITHUB_SHA:?}" ]]
[[ -z $(git -C "$root" status --porcelain --untracked-files=all) ]]

sha() { sha256sum -- "$1" | cut -d' ' -f1; }
download() {
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    --connect-timeout 15 --max-time 300 --retry 2 --output "$2" "$1"
}
disk_at_least() {
  local free
  free=$(df -Pk -- "$scope" | awk 'NR==2 {print $4}')
  [[ "$free" =~ ^[0-9]+$ && "$free" -ge "$1" ]]
}

phase=NATIVE_ORACLE
oracle_sha=$(python3 -B "$root/tests/linux-guided-model/native_gate.py" --check "$1")
[[ "$oracle_sha" =~ ^[a-f0-9]{64}$ ]]
assets="$scope/assets"
driver="$assets/driver-build/driver/bin/tauri-driver"
app="$assets/install-data/kareero-programs/releases/$revision/kareero"

build() {
  phase=SOURCE
  disk_at_least 9500000
  git -C "$root" merge-base --is-ancestor "$revision" HEAD
  for name in product seed-source; do
    git clone --shared --no-checkout -- "$root" "$scope/$name" >/dev/null
    git -C "$scope/$name" checkout --detach "$revision" >/dev/null
    [[ $(git -C "$scope/$name" rev-parse 'HEAD^{tree}') == "$tree" ]]
    [[ -z $(git -C "$scope/$name" status --porcelain --untracked-files=all) ]]
  done

  phase=BUILD
  export CARGO_TARGET_DIR="$scope/build" CARGO_BUILD_JOBS=3 RUSTUP_TOOLCHAIN=1.96.0
  mkdir -p "$assets/install-home" "$assets/install-data" "$assets/driver-build"
  python3 -B "$scope/product/tools/distribution/package_unix.py" \
    --product "$scope/product" --output "$scope/distribution" >"$scope/build.log" 2>&1
  mapfile -t packages < <(find "$scope/distribution" -maxdepth 1 -type f -name 'Kareero-*-linux-x86_64-*.tar.gz')
  [[ ${#packages[@]} == 1 ]]
  archive_sha=$(sha "${packages[0]}")

  phase=BUILD_SEED
  python3 -B "$root/tests/linux-native-model/stage.py" "$scope/seed-source"
  (
    cd "$scope/seed-source"
    npm ci --no-audit --no-fund
    npm run build
    cargo build --manifest-path src-tauri/Cargo.toml --release --locked --bin kareero-native-guided-qualification
  ) >"$scope/build-seed.log" 2>&1
  install -m 0500 -- "$scope/build/release/kareero-native-guided-qualification" "$assets/seed"
  seed_sha=$(sha "$assets/seed")
  rm -rf -- "$scope/build"
  unset CARGO_TARGET_DIR

  phase=DRIVER_BUILD
  python3 -B "$verifier/build-driver.py" "$assets/driver-build"
  driver_sha=$(sha "$driver")
  [[ $(sha /usr/bin/WebKitWebDriver) == "$native_sha" ]]

  phase=INSTALL
  mkdir "$scope/package"
  tar --extract --gzip --no-same-owner --strip-components=1 --directory "$scope/package" --file "${packages[0]}"
  [[ $(sha "${packages[0]}") == "$archive_sha" ]]
  HOME="$assets/install-home" XDG_DATA_HOME="$assets/install-data" \
    XDG_CONFIG_HOME="$assets/install-home/.config" XDG_STATE_HOME="$assets/install-home/.local/state" \
    "$scope/package/linux_install.py" install >"$scope/install.log" 2>&1
  app_sha=$(sha "$app")
  python3 -B - "$scope/package/release.json" "$revision" "$app" "$app_sha" <<'PY'
import json
from pathlib import Path
import sys
manifest = json.loads(Path(sys.argv[1]).read_bytes())
assert manifest["architecture"] == "x86_64" and manifest["revision"] == sys.argv[2]
assert manifest["files"]["kareero"] == {"sha256": sys.argv[4], "bytes": Path(sys.argv[3]).stat().st_size}
PY
  [[ -z $(git -C "$scope/product" status --porcelain --untracked-files=all) ]]

  phase=BUILD_HANDOFF
  printf '%s\n' "$GITHUB_SHA" "$oracle_sha" "$archive_sha" "$app_sha" "$seed_sha" "$driver_sha" > "$scope/ready.tmp"
  mv -- "$scope/ready.tmp" "$scope/ready"
  printf '{"schema":"linux-guided-webdriver-build-v1","outcome":"PASS","revision":"%s","tree":"%s","archiveSha256":"%s","appSha256":"%s","seedSha256":"%s","driverSha256":"%s"}\n' \
    "$revision" "$tree" "$archive_sha" "$app_sha" "$seed_sha" "$driver_sha"
}

if [[ "$action" == build ]]; then
  build
  exit 0
fi

phase=BUILD_HANDOFF
[[ -f "$scope/ready" && ! -L "$scope/ready" && -O "$scope/ready" ]]
mapfile -t ready < "$scope/ready"
[[ ${#ready[@]} == 6 && ${ready[0]} == "$GITHUB_SHA" && ${ready[1]} == "$oracle_sha" ]]
for digest in "${ready[@]:2}"; do [[ "$digest" =~ ^[a-f0-9]{64}$ ]]; done
archive_sha=${ready[2]}
app_sha=${ready[3]}
seed_sha=${ready[4]}
driver_sha=${ready[5]}
mapfile -t packages < <(find "$scope/distribution" -maxdepth 1 -type f -name 'Kareero-*-linux-x86_64-*.tar.gz')
[[ ${#packages[@]} == 1 && $(sha "${packages[0]}") == "$archive_sha" ]]
[[ $(sha "$app") == "$app_sha" && $(sha "$assets/seed") == "$seed_sha" && $(sha "$driver") == "$driver_sha" ]]
[[ $(sha /usr/bin/WebKitWebDriver) == "$native_sha" ]]
[[ $(git -C "$scope/product" rev-parse HEAD) == "$revision" && $(git -C "$scope/product" rev-parse 'HEAD^{tree}') == "$tree" ]]
[[ -z $(git -C "$scope/product" status --porcelain --untracked-files=all) ]]

outer=$(stat -Lc %i /proc/self/ns/net)
args=(--outer "$outer" --app "$app" --app-sha "$app_sha" --seed "$assets/seed" --seed-sha "$seed_sha"
      --driver "$driver" --driver-sha "$driver_sha" --native /usr/bin/WebKitWebDriver
      --native-sha "$native_sha" --webkit-sha "$webkit_sha")
run_scope() {
  local kind=$1
  shift
  local profile="$scope/$kind"
  mkdir -m 0700 "$profile" "$profile"/{h,d,c,k,s}
  sudo -n unshare --net --pid --fork --kill-child --mount-proc --ipc --mount --propagation private \
    /bin/bash "$verifier/scope.sh" "$profile" "$(id -u)" "$(id -g)" "$verifier" "$assets" "$@"
}

phase=INTERFACE
if ! run_scope ui "$verifier/preflight.py" "${args[@]}" --accessibility >"$scope/interface.log" 2>&1; then
  PYTHONPATH="$root/tests/linux-guided-model" python3 -B "$verifier/admission.py" "${args[@]}" \
    --interface "$scope/interface.log" --diagnose >"$scope/interface.receipt"
  exit 1
fi
PYTHONPATH="$root/tests/linux-guided-model" python3 -B "$verifier/admission.py" "${args[@]}" \
  --interface "$scope/interface.log" >"$scope/interface.receipt"

phase=DOWNLOAD
disk_at_least 3100000
[[ $(awk '/^MemAvailable:/{print $2}' /proc/meminfo) -ge 5000000 ]]
runtime=b12648
model_commit=bc640142c66e1fdd12af0bd68f40445458f3869b
runtime_url="https://github.com/ggml-org/llama.cpp/releases/download/$runtime/llama-$runtime-bin-ubuntu-x64.tar.gz"
model_base="https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/$model_commit"
download "$model_base/LICENSE" "$scope/model-license"
[[ $(sha "$scope/model-license") == 5de36594c10839788a8c589443a8ef9d8b8d17c65a1b5807206ae037fc36c6bd ]]
download "https://raw.githubusercontent.com/ggml-org/llama.cpp/$runtime/LICENSE" "$scope/runtime-license"
[[ $(sha "$scope/runtime-license") == 94f29bbed6a22c35b992c5c6ebf0e7c92f13b836b90f36f461c9cf2f0f1d010d ]]
download "$runtime_url" "$scope/runtime.tar.gz"
[[ $(stat -c %s "$scope/runtime.tar.gz") == 23297271 && $(sha "$scope/runtime.tar.gz") == "$runtime_sha" ]]
mkdir "$assets/runtime"
tar --extract --gzip --no-same-owner --directory "$assets/runtime" --file "$scope/runtime.tar.gz"
mapfile -t servers < <(find "$assets/runtime" -type f -name llama-server)
[[ ${#servers[@]} == 1 && -x "${servers[0]}" ]]
server_sha=$(sha "${servers[0]}")
[[ "$server_sha" == "$runtime_elf_sha" ]]
download "$model_base/Qwen3-4B-Q4_K_M.gguf" "$assets/model.gguf"
[[ $(stat -c %s "$assets/model.gguf") == 2497280256 && $(sha "$assets/model.gguf") == "$model_sha" ]]

phase=LIVE_TURN
mkdir "$scope/checker"
if run_scope live "$verifier/live.py" "${args[@]}" --interface "$scope/interface.log" \
    --scope "$scope/checker" --source "$scope/product" --server "${servers[0]}" \
    --server-sha "$server_sha" --model "$assets/model.gguf" >"$scope/live.log" 2>&1; then
  status=0
else
  status=$?
fi
PYTHONPATH="$root/tests/linux-guided-model" python3 -B "$verifier/project.py" "$scope/live.log" \
  "$status" "$archive_sha" "$oracle_sha" "$scope/interface.receipt" >"$scope/live.receipt"
