#!/bin/bash
# The fixed reviewed dispatch only. The ordinary Checks jobs run as before.
set -Eeuo pipefail
umask 077
# Keep the hosted job's pinned Rust tooling on PATH for the ordinary build.
# The root scope and dropped account use separate fixed executable paths.
exec 3>&1
verifier=$(realpath "$(dirname "$0")" 2>/dev/null)
repository=Ejupi-Labs/kareero-harness
ref=refs/heads/feature/verify-original-saved-cv
phase=CANDIDATE
revision= tree= executable= scope= earlier= current= instrumentation=
if ! logs=$(mktemp -d "${RUNNER_TEMP:?}/kareero-cv-logs.XXXXXXXX" 2>/dev/null); then
  printf '%s\n' '{"schema":"linux-saved-cv-v9","outcome":"INCOMPLETE","refusal":"STAGE"}' >&3
  exit 1
fi

finish() {
  local status=$? report= unclean_report= report_status=1 mounts= host_init= scope_retired=yes cleanup=confirmed
  trap - EXIT
  if [[ -n "$scope" ]]; then
    # unshare waits for its PID-namespace init, and that namespace cannot
    # survive init's exit. Refuse any leaked mount in the outer namespace.
    if sudo -n /usr/bin/test -e "$scope/host-init"; then
      if [[ $(sudo -n /usr/bin/stat -c '%u:%g:%a:%h' "$scope/host-init") != 0:0:600:1 ]] || \
         ! host_init=$(sudo -n /usr/bin/cat "$scope/host-init") || [[ ! $host_init =~ ^[1-9][0-9]*$ || $host_init == 1 ]]; then
        scope_retired=no
      else
        for check in {1..50}; do
          sudo -n /usr/bin/test ! -e "/proc/$host_init" && break
          sleep 0.1
        done
        sudo -n /usr/bin/test ! -e "/proc/$host_init" || scope_retired=no
      fi
    elif [[ $phase != STAGE && $phase != NAMESPACE_CREATE && $phase != NAMESPACE_ENTRY ]]; then
      scope_retired=no
    fi
    if [[ $scope_retired != yes ]] || ! mounts=$(findmnt -rn -o TARGET) || \
       awk -v scope="$scope" '$0 == scope || index($0,scope "/") == 1 {found=1} END {exit !found}' <<<"$mounts" || \
       ! sudo -n /usr/bin/rm -rf --one-file-system -- "$scope" || \
       ! sudo -n /usr/bin/test ! -e "$scope"; then
      cleanup=unconfirmed
    fi
  fi
  if report=$(python3 -B -E -s "$verifier/receipt.py" "$logs/observer.json" \
      "$revision" "$tree" "$executable" "$phase" "$status" "$logs/scope.log" "$cleanup" "$earlier" "$current" "$instrumentation"); then
    report_status=0
  fi
  # Prepare the independently refused cleanup receipt before deleting either
  # private stream, so a failed log retirement cannot replace the original stop.
  if [[ $cleanup == confirmed ]]; then
    unclean_report=$(python3 -B -E -s "$verifier/receipt.py" "$logs/observer.json" \
      "$revision" "$tree" "$executable" "$phase" "$status" "$logs/scope.log" unconfirmed "$earlier" "$current" "$instrumentation") || true
  else
    unclean_report=$report
  fi
  if ! rm -rf -- "$logs" || [[ -e "$logs" ]]; then
    report_status=1
    report=$unclean_report
  fi
  if [[ -n "$report" ]]; then
    printf '%s\n' "$report" >&3
  else
    printf '%s\n' '{"schema":"linux-saved-cv-v9","outcome":"INCOMPLETE","refusal":"REPORT"}' >&3
    report_status=1
  fi
  exit "$report_status"
}
trap finish EXIT
exec >"$logs/private.log" 2>&1

[[ $# == 0 && $(id -u) != 0 && $(uname -m) == x86_64 ]]
[[ ${GITHUB_EVENT_NAME:-} == workflow_dispatch && ${GITHUB_REPOSITORY:-} == "$repository" ]]
[[ ${GITHUB_REF:-} == "$ref" && ${GITHUB_REF_TYPE:-} == branch && ${GITHUB_RUN_ATTEMPT:-} == 1 ]]
[[ ${GITHUB_WORKFLOW:-} == Checks && ${GITHUB_WORKFLOW_REF:-} == "$repository/.github/workflows/check.yml@$ref" ]]
[[ ${GITHUB_SHA:-} =~ ^[0-9a-f]{40}$ && ${GITHUB_WORKFLOW_SHA:-} == "$GITHUB_SHA" ]]
[[ ${RUNNER_OS:-} == Linux && ${RUNNER_ARCH:-} == X64 ]]
grep -qx 'ID=ubuntu' /etc/os-release
grep -qx 'VERSION_ID="26.04"' /etc/os-release
root=$(git -C "$verifier" rev-parse --show-toplevel)
[[ $(realpath -- "${GITHUB_WORKSPACE:?}") == "$root" ]]
revision=$(git -C "$root" rev-parse HEAD)
tree=$(git -C "$root" rev-parse 'HEAD^{tree}')

require_source() {
  local remote credential_status=0
  [[ $(git -C "$root" rev-parse HEAD) == "$revision" && $revision == "$GITHUB_SHA" ]]
  [[ $(git -C "$root" rev-parse 'HEAD^{tree}') == "$tree" ]]
  [[ -z $(git -C "$root" status --porcelain --untracked-files=all) ]]
  remote=$(git -C "$root" config --local --get-all remote.origin.url)
  [[ $remote == "https://github.com/$repository" || $remote == "https://github.com/$repository.git" ]]
  git -C "$root" config --name-only --get-regexp \
    '^(http(\..*)?\.extraheader|credential(\..*)?\.(helper|username|password)|core\.sshcommand|include(if\..*)?\.path|url\..*\.insteadof)$' \
    >/dev/null || credential_status=$?
  [[ $credential_status == 1 ]]
}
require_source

phase=CONTROLS
# Checkout is shallow. One additional pinned repository supplies the old
# writer, while the candidate remains the sole source of test instrumentation.
previous="$root/src-tauri/target/earlier-reorder-source"
previous_commit=a94770b7ea8e0e1994f4d01eca7ed70844a256c6
previous_tree=a3259ae9e5f50d68934a3ebd3f39544027ae86fc
[[ $(git -C "$previous" rev-parse --show-toplevel) == "$previous" ]]
[[ $(git -C "$previous" rev-parse HEAD) == "$previous_commit" ]]
[[ $(git -C "$previous" rev-parse 'HEAD^{tree}') == "$previous_tree" ]]
[[ -z $(git -C "$previous" status --porcelain --untracked-files=all) ]]
# Only the source-control tests read both revisions from the same object view.
GIT_ALTERNATE_OBJECT_DIRECTORIES="$previous/.git/objects" \
  python3 -B -E -s -m unittest discover -s "$verifier" -p 'test_*.py'

phase=BUILD
export RUSTUP_TOOLCHAIN=1.96.0 CARGO_TARGET_DIR="$root/src-tauri/target"
cargo metadata --manifest-path "$root/src-tauri/Cargo.toml" --locked --no-deps --format-version 1 >"$logs/metadata.json"
# Only this candidate library test build uses the qualification profile.
# Cargo artifact records omit overflow checks; the explicit Cargo argument supplies that control.
cargo test --manifest-path "$root/src-tauri/Cargo.toml" --locked --package kareero --lib --no-run \
  --config 'profile.test.package.kareero.opt-level=1' \
  --config 'profile.test.package.kareero.debug-assertions=true' \
  --config 'profile.test.package.kareero.overflow-checks=true' \
  --message-format=json >"$logs/cargo.jsonl" 2>"$logs/cargo.log"
require_source

phase=ARTIFACT
python3 -B -E -s "$verifier/select_artifact.py" "$logs/metadata.json" "$logs/cargo.jsonl" \
  "$root/src-tauri/Cargo.toml" "$CARGO_TARGET_DIR" --v9-current >"$logs/selected"
mapfile -t selection <"$logs/selected"
[[ ${#selection[@]} == 2 && ${selection[1]} =~ ^[0-9a-f]{64}$ ]]
artifact=${selection[0]}; executable=${selection[1]}

# Only an archived test build may pause the domain writer. Neither the live
# candidate nor the historical checkout receives a probe or a new file.
build_writer() (
  set -euo pipefail
  role=$1 repository_path=$2 commit=$3 source_tree=$4
  work="$logs/$role"
  mkdir -m 0700 "$work" "$work/source"
  git -C "$repository_path" archive "$commit" | tar -xf - -C "$work/source" --no-same-owner
  python3 -BIS "$verifier/prepare_reorder_writer.py" "$role" "$repository_path" "$work/source" "$commit" "$source_tree"
  manifest="$work/source/src-tauri/Cargo.toml"
  export CARGO_TARGET_DIR="$work/target" CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
  cargo metadata --manifest-path "$manifest" --offline --locked --no-deps --format-version 1 >"$work/metadata"
  cargo test --manifest-path "$manifest" --offline --locked --package kareero --lib --no-run \
    --message-format=json >"$work/cargo.jsonl" 2>"$work/build.log"
  python3 -B -E -s "$verifier/select_artifact.py" "$work/metadata" "$work/cargo.jsonl" \
    "$manifest" "$CARGO_TARGET_DIR" >"$work/selected"
  mapfile -t image <"$work/selected"
  [[ ${#image[@]} == 2 && ${image[1]} =~ ^[0-9a-f]{64}$ ]]
  install -m 0500 -- "${image[0]}" "$logs/$role-image"
  printf '%s\n' "${image[1]}" >"$logs/$role-digest"
  rm -rf --one-file-system -- "$work"
)
phase=BUILD
instrumentation=$(
  cd "$verifier"
  sha256sum -- prepare_reorder_writer.py reorder_actor.rs | sha256sum | cut -d' ' -f1
)
[[ $instrumentation =~ ^[0-9a-f]{64}$ ]]
build_writer historical "$previous" "$previous_commit" "$previous_tree"
build_writer current "$root" "$revision" "$tree"
earlier=$(<"$logs/historical-digest")
current=$(<"$logs/current-digest")
[[ $earlier =~ ^[0-9a-f]{64}$ && $current =~ ^[0-9a-f]{64}$ ]]
[[ $earlier != "$current" && $earlier != "$executable" && $current != "$executable" ]]
require_source
printf 'earlier %s\ncurrent %s\n' "$earlier" "$current" >"$logs/writer-images"

phase=STAGE
uid=61001; gid=61001; account=kareero-cv-fixture
for database in passwd group; do
  for value in "$uid" "$account"; do
    lookup=0
    getent "$database" "$value" >/dev/null || lookup=$?
    [[ $lookup == 2 ]]
  done
done
[[ $(id -u) != "$uid" && $(id -g) != "$gid" ]]
for runner_group in $(id -G); do
  [[ $runner_group != "$gid" ]]
done
scope_candidate=$(sudo -n mktemp -d /var/lib/kareero-saved-cv.XXXXXXXX)
[[ $scope_candidate =~ ^/var/lib/kareero-saved-cv\.[A-Za-z0-9]{8}$ ]]
scope=$scope_candidate
# Install only fixed candidate files; code executed as root is no longer writable by the runner.
sudo -n install -d -o root -g root -m 0755 "$scope/jail" "$scope/jail/kareero-cv-scope" "$scope/jail/kareero-cv-scope/helpers"
stage_helper() {
  local leaf=$1 destination=$2 mode=$3 expected actual
  expected=$(git -C "$root" show "$revision:tests/linux-saved-cv/$leaf" | sha256sum)
  sudo -n install -o root -g root -m "$mode" -- "$verifier/$leaf" "$destination"
  actual=$(sudo -n sha256sum -- "$destination")
  [[ ${actual%% *} == "${expected%% *}" ]]
}
stage_helper scope.sh "$scope/scope.sh" 0500
stage_helper scope_helpers.sh "$scope/scope_helpers.sh" 0400
for helper in account_bootstrap.py native_scope.py observe.py case_results.py \
    ordinary_publication.py ordinary_publication_records.py published_save_records.py first_reservation.py interrupted_reservation.py later_word_save.py visit_progress.py \
    reorder_images.py reorder_during_inspection.py reorder_during_inspection_records.py; do
  stage_helper "$helper" "$scope/jail/kareero-cv-scope/helpers/$helper" 0444
done
stage_writer() {
  local source=$1 destination=$2 expected=$3 actual
  sudo -n install -o root -g root -m 0555 -- "$source" "$destination"
  actual=$(sudo -n sha256sum -- "$destination")
  [[ ${actual%% *} == "$expected" ]]
}
fixed="$scope/jail/kareero-cv-scope"
stage_writer "$artifact" "$fixed/test-image" "$executable"
stage_writer "$logs/historical-image" "$fixed/earlier-writer" "$earlier"
stage_writer "$logs/current-image" "$fixed/current-writer" "$current"
sudo -n install -o root -g root -m 0444 -- "$logs/writer-images" "$fixed/writer-images"
sudo -n cmp -s -- "$logs/writer-images" "$fixed/writer-images"
require_source

phase=NAMESPACE_CREATE
outer=()
for namespace in mnt net pid ipc; do
  outer+=("$(stat -Lc %i "/proc/self/ns/$namespace")")
done
status=0
timeout --signal=TERM --kill-after=5s 74m sudo -n /usr/bin/unshare --mount --net --pid --fork --kill-child --ipc \
  --propagation private /bin/bash "$scope/scope.sh" "$scope" "$executable" "$uid" "$gid" "${outer[@]}" \
  3>&- >"$logs/observer.json" 2>"$logs/scope.log" || status=$?
case "$status" in
  90) phase=CREDENTIALS ;;
  92) phase=NSS ;;
  93) phase=IMAGE ;;
  94) phase=NATIVE_HANDLES ;;
  95) phase=NATIVE_NAMESPACES ;;
  96) phase=NATIVE_MOUNTS ;;
  97) phase=NATIVE_NETWORK ;;
  98) phase=NATIVE_PATHS ;;
  99) phase=NSS_CONFIGURATION ;;
  100) phase=ACCOUNT_BOOTSTRAP ;;
  101) phase=NATIVE_IMPORT ;;
  102) phase=OBSERVER_IMPORT ;;
  103) phase=NATIVE_EXEC ;;
  104) phase=OBSERVER_EXEC ;;
  126) phase=RUNTIME_ACCESS ;;
  127) phase=RUNTIME_MISSING ;;
  124|137) phase=LIMIT ;;
  *)
    if [[ -s "$logs/observer.json" ]]; then
      phase=OBSERVATION
    elif [[ $status == 0 ]]; then
      phase=REPORT
    elif [[ $(sudo -n /usr/bin/stat -c '%u:%g:%a:%h' "$scope/root-phase") == 0:0:600:1 ]]; then
      # Only the fixed root-owned stage atoms may appear in public outcomes.
      root_phase=$(sudo -n /usr/bin/cat "$scope/root-phase")
      case "$root_phase" in
        NAMESPACE_ENTRY|STAGED_SCOPE|RUNTIME_LAYOUT|MOUNT_RUNTIME|MOUNT_PROC|MOUNT_PRIVATE|DEVICE_SETUP|ACCOUNT_SETUP|LIMIT_SETUP|FIXED_CHROOT|FIXED_SETPRIV|FIXED_ENV|FIXED_PYTHON)
          phase=$root_phase ;;
        PRIVILEGE_DROP)
          # Never publish child output, account paths or arguments. A launcher
          # rejection and an interpreter failure are different incomplete cases.
          phase=PRIVILEGE_DROP
          if LC_ALL=C grep -aqE '^(Fatal Python error:|/usr/bin/python3:|Traceback \(most recent call last\):)' "$logs/scope.log"; then
            phase=PYTHON_START
          fi ;;
        *) phase=REPORT ;;
      esac
    fi ;;
esac
exit "$status"
