#!/usr/bin/env bash
# Exercise each installed editor journey in a separately retired account.
set -euo pipefail
umask 077

[[ $# == 4 && $GITHUB_EVENT_NAME == workflow_dispatch && $GITHUB_RUN_ATTEMPT == 1 ]]
[[ $GITHUB_REPOSITORY == Ejupi-Labs/kareero-harness ]]
paired=no
case "$GITHUB_REF" in
    refs/heads/recover-wording-when-the-saved-cv-changes) ;;
    refs/heads/check-the-saved-graphical-receipt-after-reopening) paired=yes ;;
    *) exit 1 ;;
esac
[[ $RUNNER_ENVIRONMENT == github-hosted && $RUNNER_OS == Linux && $RUNNER_ARCH == X64 ]]
[[ $(id -u) != 0 && $(uname -m) == x86_64 ]]
grep -Fxq 'VERSION_ID="26.04"' /etc/os-release
grep -Fxq 'ID=ubuntu' /etc/os-release
archive=$(realpath "$1")
package_receipt=$(realpath "$2")
revision=$3
tree=$4
driver=$(realpath "$(dirname "$0")")
[[ $revision =~ ^[a-f0-9]{40}$ && $tree =~ ^[a-f0-9]{40}$ ]]
[[ $EXPECTED_REVISION == "$revision" && $(pwd -P) == "$PWD" ]]
product=$PWD
if [[ $paired == yes ]]; then
    [[ $revision == e288572be44095e0e7d13a595347e2551435748d && $tree == 07534c0e87e4a2840d53002de5ad7d3f8345a736 ]]
    [[ $GITHUB_WORKFLOW_REF == "$GITHUB_REPOSITORY/.github/workflows/linux-desktop.yml@$GITHUB_REF" ]]
    [[ $GITHUB_WORKFLOW_SHA == "$GITHUB_SHA" && $GITHUB_SHA != "$revision" ]]
    verifier="$GITHUB_WORKSPACE/verifier"
    [[ $product == "$GITHUB_WORKSPACE/product" && $driver == "$verifier/tests/desktop-distribution" ]]
    [[ $(git -C "$verifier" rev-parse HEAD) == "$GITHUB_SHA" ]]
    [[ -z $(git -C "$verifier" status --porcelain --untracked-files=all) ]]
    git -C "$verifier" merge-base --is-ancestor "$revision" HEAD
else
    [[ $GITHUB_SHA == "$revision" && $product == "$GITHUB_WORKSPACE" ]]
    [[ $driver == "$product/tests/desktop-distribution" ]]
fi
[[ $(git log -1 --format='%H %T') == "$revision $tree" && -z $(git status --porcelain --untracked-files=all) ]]
[[ $archive == "$RUNNER_TEMP"/* && $package_receipt == "$RUNNER_TEMP"/* ]]
[[ $(basename "$archive") =~ ^[a-zA-Z0-9._-]+\.tar\.gz$ ]]
workspace=$(mktemp -d "${RUNNER_TEMP:?}/kareero-cv-workspace.XXXXXXXXXX")
trap 'rm -rf -- "$workspace"' EXIT

# Keep compiler output, native fixtures and every account detail private.
target=$workspace/target
mkdir -m 0700 "$target"
(
    export CARGO_TARGET_DIR="$target" CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
    cargo metadata --manifest-path src-tauri/Cargo.toml --locked --no-deps --format-version 1 >"$workspace/cargo.metadata.json"
    cargo test --manifest-path src-tauri/Cargo.toml --lib --locked --no-run --message-format=json \
        --target-dir "$target" >"$workspace/cargo.jsonl"
) 2>"$workspace/build.stderr" || { echo 'sourced-cv-producer-build'; exit 1; }
image=$(python3 -B "$driver/installed_sourced_cv_producer.py" "$PWD" "$workspace/cargo.metadata.json" \
    "$workspace/cargo.jsonl" "$target" "$revision" "$tree")
read -r producer producer_sha extra <<<"$image"
[[ -z $extra && $producer == "$target/debug/deps/"* && $producer_sha =~ ^[0-9a-f]{64}$ ]]
package_pins=$(python3 -B - "$package_receipt" "$revision" "$tree" "$GITHUB_SHA" <<'PY'
import json, re, sys
from pathlib import Path
import hashlib
raw = Path(sys.argv[1]).read_bytes()
data = json.loads(raw)
if data.get("workflowRevision") != sys.argv[4] or data.get("event") != "workflow_dispatch":
    raise SystemExit(1)
if (data["schema"], data["outcome"], data["sourceRevision"], data["tree"], data["platform"], data["variant"]) != (
        "current-linux-package-v1", "PASS", sys.argv[2], sys.argv[3], "linux-x86_64", "default"):
    raise SystemExit(1)
pins = [data["archive"]["sha256"], data["members"]["kareero"]["sha256"],
        data["members"]["kareero-listing-host"]["sha256"]]
if not all(re.fullmatch(r"[a-f0-9]{64}", pin) for pin in pins):
    raise SystemExit(1)
print(*pins, hashlib.sha256(raw).hexdigest())
PY
)
read -r archive_sha desktop_sha receiver_sha receipt_sha <<<"$package_pins"
test "$(sha256sum "$archive" | cut -d' ' -f1)" = "$archive_sha"
pins=(--sourceRevision "$revision" --tree "$tree" --archiveSha256 "$archive_sha" --desktopSha256 "$desktop_sha" --receiverSha256 "$receiver_sha")

run_route() (
    set -euo pipefail
    local account=kareero-cv-check stage= unit= created=no uid= service=no
    trap 'cleanup' EXIT
    cleanup() {
        local status=$? closed=yes
        trap - EXIT
        set +e
        if [[ "$service" == yes ]]; then
            sudo -n systemctl stop "$unit" >/dev/null 2>&1
            for _ in {1..20}; do
                if [[ "$(sudo -n systemctl show -p LoadState --value "$unit" 2>/dev/null)" == not-found ]]; then break; fi
                sleep 0.25
            done
            if [[ "$(sudo -n systemctl show -p LoadState --value "$unit" 2>/dev/null)" != not-found ]]; then closed=no; fi
        fi
        if [[ "$created" == yes ]]; then
            if [[ "$(getent passwd "$account" | cut -d: -f3,6)" != "$uid:$stage/home" ]]; then closed=no; fi
            sudo -n pgrep -u "$uid" >/dev/null 2>&1
            if [[ $? != 1 ]]; then closed=no; fi
            if [[ "$closed" == yes ]]; then
                if [[ "$service" == yes ]]; then
                    sudo -n -u "$account" /usr/bin/env -i HOME="$stage/home" PATH=/usr/bin:/bin LANG=C.UTF-8 \
                        /usr/bin/python3 -EsB "$stage/$check" "${pins[@]}" recover \
                        >"$reports/result.json" 2>"$reports/result.recovery.stderr"
                    if [[ $? != 0 && "$status" == 0 ]]; then status=96; fi
                    sudo -n pgrep -u "$uid" >/dev/null 2>&1
                    if [[ $? != 1 ]]; then closed=no; fi
                fi
            fi
            if [[ "$closed" == yes ]]; then
                sudo -n /usr/sbin/userdel "$account" >/dev/null 2>&1 || closed=no
                if getent passwd "$account" >/dev/null || getent group "$account" >/dev/null; then closed=no; fi
            fi
        fi
        if [[ "$closed" == yes && "$stage" =~ ^/var/lib/kareero-cv\.[a-zA-Z0-9]{10}$ ]]; then
            sudo -n rm -rf --one-file-system -- "$stage" >/dev/null 2>&1 || closed=no
        fi
        if [[ "$closed" != yes ]]; then exit 97; fi
        exit "$status"
    }

    if getent passwd "$account" >/dev/null || getent group "$account" >/dev/null; then exit 1; fi
    stage=$(sudo -n mktemp -d /var/lib/kareero-cv.XXXXXXXXXX)
    [[ "$stage" =~ ^/var/lib/kareero-cv\.[a-zA-Z0-9]{10}$ ]]
    unit="kareero-cv-${stage##*.}.service"
    sudo -n /usr/sbin/useradd --system --no-create-home --no-log-init --user-group \
        --home-dir "$stage/home" --shell /usr/sbin/nologin "$account"
    created=yes
    uid=$(id -u "$account")
    [[ "$uid" =~ ^[1-9][0-9]*$ ]]
    sudo -n install -d -m 0700 -o "$account" -g "$account" "$stage/home" \
        "$stage/home/.local" "$stage/home/.local/share" "$stage/home/config" "$stage/home/cache" \
        "$stage/home/state" "$stage/home/runtime"
    for source in "${sources[@]}"; do
        [[ $source =~ ^[a-z_]+\.(py|sh)$ ]]
        sudo -n install -m 0440 -g "$account" "$driver/$source" "$stage/$source"
    done
    sudo -n install -m 0550 -g "$account" "$producer" "$stage/seed-producer"
    sudo -n install -m 0440 -g "$account" "$archive" "$stage/$(basename "$archive")"
    sudo -n install -m 0440 -g "$account" "$package_receipt" "$stage/package.json"
    [[ $(sudo -n sha256sum "$stage/package.json" | cut -d' ' -f1) == "$receipt_sha" ]]
    sudo -n chgrp "$account" "$stage"
    sudo -n chmod 0750 "$stage"
    service=yes
    sudo -n systemd-run --quiet --wait --pipe --collect --unit="$unit" --uid="$account" --gid="$account" \
        --working-directory="$stage/home" --property=RuntimeMaxSec=480s --property=TimeoutStopSec=15s \
        --property=KillMode=control-group --property=MemoryMax=4G --property=MemorySwapMax=0 --property=TasksMax=256 \
        --property=UMask=0077 --property=PrivateNetwork=yes --property=PrivateTmp=yes --property=NoNewPrivileges=yes \
        --property=ProtectSystem=strict --property=ProtectHome=yes --property=ReadWritePaths="$stage/home" \
        /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$stage/home" \
        XDG_CONFIG_HOME="$stage/home/config" XDG_DATA_HOME="$stage/home/.local/share" \
        XDG_CACHE_HOME="$stage/home/cache" XDG_STATE_HOME="$stage/home/state" XDG_RUNTIME_DIR="$stage/home/runtime" \
        GDK_BACKEND=x11 GTK_MODULES=atk-bridge \
        /usr/bin/dbus-run-session -- /usr/bin/xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
        /usr/bin/python3 -EsB "$stage/$check" "${pins[@]}" \
        run "$stage/$(basename "$archive")" "$stage/package.json" \
        >"$reports/result.stdout" 2>"$reports/result.stderr"
)

# Reuse only the verified build and package. Create the second account after
# the first has been removed. Never recover one result for the other route.
check_application() (
    set -euo pipefail
    local check=$1 count=$2
    local reports="$workspace/$check"
    mkdir -m 0700 "$reports"
    bindings=$(cd "$driver" && python3 -BS - "$product" "$check" <<'PY'
from pathlib import Path
import sys
if sys.argv[2] == "installed_sourced_cv_check.py":
    from installed_sourced_cv_check import FIXTURES, SOURCES, input_digest
elif sys.argv[2] == "installed_panta_cv_check.py":
    from installed_panta_cv_check import FIXTURES, SOURCES, input_digest
elif sys.argv[2] == "installed_pending_cv_check.py":
    from installed_pending_cv_check import FIXTURES, SOURCES, input_digest
elif sys.argv[2] == "installed_pair_cv_check.py":
    from installed_pair_cv_check import FIXTURES, SOURCES, input_digest
else:
    raise SystemExit(1)

if len(set(SOURCES)) != len(SOURCES) or sys.argv[2] not in SOURCES:
    raise SystemExit(1)

print(input_digest(Path.cwd(), SOURCES), input_digest(Path(sys.argv[1]), FIXTURES), *SOURCES)
PY
    )
    read -r driver_sha fixture_sha names <<<"$bindings"
    read -r -a sources <<<"$names"
    [[ $driver_sha =~ ^[0-9a-f]{64}$ && $fixture_sha =~ ^[0-9a-f]{64}$ && ${#sources[@]} == "$count" ]]
    pins+=(--producerSha256 "$producer_sha" --driverSha256 "$driver_sha" --fixtureSha256 "$fixture_sha")

    # Accept the bounded report only after the account and service are gone.
    set +e
    run_route >"$reports/carrier.log" 2>&1
    status=$?
    set -e
    python3 -B "$driver/$check" "${pins[@]}" summarize "$reports/result.json" "$status"
    exit "$status"
)

if [[ $paired == yes ]]; then
    check_application installed_pair_cv_check.py 23
else
    check_application installed_sourced_cv_check.py 11
    check_application installed_panta_cv_check.py 18
    check_application installed_pending_cv_check.py 23
fi
