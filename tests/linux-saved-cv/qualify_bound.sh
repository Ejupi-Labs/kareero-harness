#!/bin/bash
# Keep the separate original-file visit independent of the historical writer visit.
set -Eeuo pipefail
umask 077
exec 3>&1
verifier=$(realpath "$(dirname "$0")" 2>/dev/null)
repository=Ejupi-Labs/kareero-harness
ref=refs/heads/feature/verify-original-saved-cv
revision= tree= executable= scope= entered=no
fallback='{"schema":"linux-confirmed-passages-v2","outcome":"INCOMPLETE","revision":null,"tree":null,"executableSha256":null,"lastStep":"none","cleanup":false}'
selector=()
if [[ $# == 1 && $1 == --recorded-launch ]]; then
  selector=(--recorded-launch)
  fallback=${fallback/linux-confirmed-passages-v2/linux-recorded-word-launch-v1}
elif [[ $# != 0 ]]; then
  printf '%s\n' "$fallback" >&3
  exit 1
fi
if ! logs=$(mktemp -d "${RUNNER_TEMP:?}/kareero-bound-logs.XXXXXXXX" 2>/dev/null); then
  printf '%s\n' "$fallback" >&3
  exit 1
fi

finish() {
  local status=$? report= refused= report_status=1 mounts= host_init= scope_retired=yes cleanup=unconfirmed
  trap - EXIT
  if [[ -n "$scope" ]]; then
    # The outer PID and mount namespace must agree the inner account has retired.
    if [[ $entered == no ]]; then
      # Staging failed before a namespace or test process could exist.
      status=1
    elif [[ $(sudo -n /usr/bin/stat -c '%u:%g:%a:%h' "$scope/host-init") != 0:0:600:1 ]] || \
       ! host_init=$(sudo -n /usr/bin/cat "$scope/host-init") || [[ ! $host_init =~ ^[1-9][0-9]*$ || $host_init == 1 ]]; then
      scope_retired=no
    else
      for check in {1..50}; do
        sudo -n /usr/bin/test ! -e "/proc/$host_init" && break
        sleep 0.1
      done
      sudo -n /usr/bin/test ! -e "/proc/$host_init" || scope_retired=no
    fi
    if [[ $scope_retired == yes ]] && mounts=$(findmnt -rn -o TARGET) && [[ -n $mounts ]] &&
       awk -v scope="$scope" '$0 == scope || index($0,scope "/") == 1 {bad=1} END {exit bad}' <<<"$mounts" &&
       sudo -n /usr/bin/rm -rf --one-file-system -- "$scope" && sudo -n /usr/bin/test ! -e "$scope"; then
      cleanup=confirmed
    fi
  fi
  if report=$(python3 -B -E -s "$verifier/finish_bound_visit.py" "$logs" \
      "$revision" "$tree" "$executable" "$status" "$cleanup" "${selector[@]}"); then
    report_status=0
  fi
  # Prepare a refusal before removing the two private evidence streams.
  refused=$(python3 -B -E -s "$verifier/finish_bound_visit.py" "$logs" \
      "$revision" "$tree" "$executable" "$status" unconfirmed "${selector[@]}") || true
  if ! rm -rf -- "$logs" || [[ -e "$logs" ]]; then
    report_status=1
    report=$refused
  fi
  if [[ -z "$report" || ${#report} -gt 2047 ]]; then
    report=$fallback
    report_status=1
  fi
  printf '%s\n' "$report" >&3
  exit "$report_status"
}
trap finish EXIT
exec >"$logs/private.log" 2>&1

[[ $# == 0 || ${#selector[@]} == 1 ]]
[[ $(id -u) != 0 && $(uname -m) == x86_64 ]]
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

[[ $revision =~ ^[0-9a-f]{40}$ && $tree =~ ^[0-9a-f]{40}$ ]]
(
  cd "$verifier"
  python3 -B -E -s -m unittest -q test_bound_qualification test_bound_reservation test_bound_recorded_snapshot test_bound_receipt \
    test_scope_controls test_first_reservation test_interrupted_reservation test_runner
)
export RUSTUP_TOOLCHAIN=1.96.0 CARGO_TARGET_DIR="$root/src-tauri/target"
cargo metadata --manifest-path "$root/src-tauri/Cargo.toml" --locked --no-deps --format-version 1 >"$logs/metadata.json"
# The verified executable uses this invocation's package-specific test profile.
# Overflow checks are explicit here because Cargo omits them from the artifact record.
build_start=$SECONDS
cargo test --manifest-path "$root/src-tauri/Cargo.toml" --locked --package kareero --lib --no-run \
  --config 'profile.test.package.kareero.opt-level=1' \
  --config 'profile.test.package.kareero.debug-assertions=true' \
  --config 'profile.test.package.kareero.overflow-checks=true' \
  --message-format=json >"$logs/cargo.jsonl" 2>"$logs/cargo.log"
build_seconds=$((SECONDS - build_start))
require_source

python3 -B -E -s "$verifier/select_artifact.py" "$logs/metadata.json" "$logs/cargo.jsonl" \
  "$root/src-tauri/Cargo.toml" "$CARGO_TARGET_DIR" --confirmed-passages >"$logs/selected"
mapfile -t selection <"$logs/selected"
[[ ${#selection[@]} == 2 && ${selection[1]} =~ ^[0-9a-f]{64}$ ]]
artifact=${selection[0]}; executable=${selection[1]}
# Keep timing outside the single closed observation receipt.
printf 'Confirmed passage library build took %d seconds.\n' "$build_seconds" >>"${GITHUB_STEP_SUMMARY:?}"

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
fixed="$scope/jail/kareero-cv-scope"
for helper in account_bootstrap.py native_scope.py observe.py case_results.py ordinary_publication.py \
    ordinary_publication_records.py published_save_records.py first_reservation.py interrupted_reservation.py \
    visit_progress.py bound_reservation.py bound_recorded_snapshot.py bound_receipt.py; do
  stage_helper "$helper" "$fixed/helpers/$helper" 0444
done
if [[ ${#selector[@]} == 1 ]]; then
  stage_helper bound_launch_claim.py "$fixed/helpers/bound_launch_claim.py" 0444
fi
printf 'revision %s\ntree %s\n' "$revision" "$tree" >"$logs/bound-source"
sudo -n install -o root -g root -m 0444 -- "$logs/bound-source" "$fixed/helpers/bound-source"
sudo -n cmp -s -- "$logs/bound-source" "$fixed/helpers/bound-source"
sudo -n install -o root -g root -m 0555 -- "$artifact" "$fixed/test-image"
check_image() {
  local actual
  actual=$(sudo -n sha256sum -- "$fixed/test-image")
  [[ ${actual%% *} == "$executable" ]]
}
check_image
require_source

outer=()
for namespace in mnt net pid ipc; do
  outer+=("$(stat -Lc %i "/proc/self/ns/$namespace")")
done
status=0
entered=yes
timeout --signal=TERM --kill-after=5s 26m sudo -n /usr/bin/unshare --mount --net --pid --fork --kill-child --ipc \
  --propagation private /bin/bash "$scope/scope.sh" "$scope" "$executable" "$uid" "$gid" "${outer[@]}" \
  3>&- >"$logs/observer.json" 2>"$logs/scope.log" || status=$?
check_image
require_source
exit "$status"
