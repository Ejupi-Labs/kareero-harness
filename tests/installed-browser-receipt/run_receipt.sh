#!/usr/bin/env bash
# Run only the staged Browser receipt check in its own hosted account.
set -euo pipefail
umask 077

[[ $# == 5 && ${GITHUB_REPOSITORY:-} == Ejupi-Labs/kareero-harness ]]
[[ ${GITHUB_EVENT_NAME:-} == workflow_dispatch && ${GITHUB_RUN_ATTEMPT:-} == 1 ]]
[[ ${GITHUB_REF:-} == refs/heads/reopen-a-saved-browser-attempt-in-the-installed-application ]]
readonly visit_limit=720s
[[ "$5" =~ ^[0-9a-f]{64}$ ]]
readonly seed_sha=$5
archive=$(realpath "$1")
package_receipt=$(realpath "$2")
revision=$3
tree=$4
driver=$(realpath "$(dirname "$0")")
seed="$(dirname "$driver")/seed-producer"
[[ "$driver" == "${RUNNER_TEMP:?}"/receipt-package.??????????/driver ]]
[[ -f "$seed" && ! -L "$seed" && -O "$seed" && $(stat -c '%a %h' "$seed") == '500 1' ]]
test "$(sha256sum "$seed" | cut -d' ' -f1)" = "$seed_sha"
[[ "$revision" =~ ^[a-f0-9]{40}$ && "$tree" =~ ^[a-f0-9]{40}$ ]]
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" != 0
test "$(uname -m)" = x86_64

workflow_tree=$(git -C "$GITHUB_WORKSPACE/verifier" rev-parse 'HEAD^{tree}')
test "$(git -C "$GITHUB_WORKSPACE/verifier" rev-parse HEAD)" = "$GITHUB_SHA"
package_pins=$(python3 -B - "$package_receipt" "$revision" "$tree" "$GITHUB_SHA" "$workflow_tree" <<'PY'
import json, re, sys
from pathlib import Path
data = json.loads(Path(sys.argv[1]).read_bytes())
if (data["schema"], data["outcome"], data["sourceRevision"], data["tree"], data["platform"], data["variant"]) != (
        "current-linux-package-v1", "PASS", sys.argv[2], sys.argv[3], "linux-x86_64", "default"):
    raise SystemExit(1)
if (data["event"], data["workflowRevision"], data["workflowTree"]) != ("workflow_dispatch", sys.argv[4], sys.argv[5]):
    raise SystemExit(1)
pins = [data["archive"]["sha256"], data["members"]["kareero"]["sha256"],
        data["members"]["kareero-listing-host"]["sha256"]]
if not all(re.fullmatch(r"[a-f0-9]{64}", pin) for pin in pins):
    raise SystemExit(1)
print(*pins)
PY
)
read -r archive_sha desktop_sha receiver_sha <<<"$package_pins"
test "$(sha256sum "$archive" | cut -d' ' -f1)" = "$archive_sha"
pins=(--sourceRevision "$revision" --tree "$tree" --archiveSha256 "$archive_sha" --desktopSha256 "$desktop_sha" --receiverSha256 "$receiver_sha")


[[ "$revision" == e5294f016efeda96adc784c312d9e5ff922af480 && "$tree" == 057f007ac982b38c5693b096b67b644cb52982fb ]]
bindings=$(/usr/bin/python3 -IBS "$driver/receipt_inputs.py")
read -r driver_sha names <<<"$bindings"
read -r -a sources <<<"$names"
[[ "$driver_sha" =~ ^[a-f0-9]{64}$ && ${#sources[@]} == 19 ]]
for source in "${sources[@]}"; do
    [[ "$source" =~ ^[a-z_]+\.py$ ]]
done
pins+=(--seedSha256 "$seed_sha" --driverSha256 "$driver_sha" --workflowRevision "$GITHUB_SHA" --workflowTree "$workflow_tree")

reports=$(mktemp -d "${RUNNER_TEMP:?}/kareero-inbox-reports.XXXXXXXXXX")
trap 'rm -rf -- "$reports"' EXIT

run_route() (
    set -euo pipefail
    # EXIT still needs these values after a redirected call unwinds its locals.
    # The subshell already isolates them from the next application visit.
    account=kareero-inbox-check stage= unit= created=no uid= service=no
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
                        /usr/bin/python3 -EsB "$stage/receipt_check.py" "${pins[@]}" recover \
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
        if [[ "$closed" == yes && "$stage" =~ ^/var/lib/kareero-inbox\.[a-zA-Z0-9]{10}$ ]]; then
            sudo -n rm -rf --one-file-system -- "$stage" >/dev/null 2>&1 || closed=no
        fi
        if [[ "$closed" != yes ]]; then exit 97; fi
        exit "$status"
    }

    if getent passwd "$account" >/dev/null || getent group "$account" >/dev/null; then exit 1; fi
    stage=$(sudo -n mktemp -d /var/lib/kareero-inbox.XXXXXXXXXX)
    [[ "$stage" =~ ^/var/lib/kareero-inbox\.[a-zA-Z0-9]{10}$ ]]
    unit="kareero-inbox-${stage##*.}.service"
    sudo -n /usr/sbin/useradd --system --no-create-home --no-log-init --user-group \
        --home-dir "$stage/home" --shell /usr/sbin/nologin "$account"
    created=yes
    uid=$(id -u "$account")
    [[ "$uid" =~ ^[1-9][0-9]*$ ]]
    sudo -n install -d -m 0700 -o "$account" -g "$account" "$stage/home" \
        "$stage/home/.local" "$stage/home/.local/share" "$stage/home/config" "$stage/home/cache" \
        "$stage/home/state" "$stage/home/runtime"
    for source in "${sources[@]}"; do
        sudo -n install -m 0440 -g "$account" "$driver/$source" "$stage/$source"
    done
    sudo -n install -m 0440 -g "$account" "$archive" "$stage/$(basename "$archive")"
    sudo -n install -m 0440 -g "$account" "$package_receipt" "$stage/package.json"
    sudo -n install -m 0550 -g "$account" "$seed" "$stage/seed-producer"
    test "$(sudo -n sha256sum "$stage/seed-producer" | cut -d' ' -f1)" = "$seed_sha"
    sudo -n chgrp "$account" "$stage"
    sudo -n chmod 0750 "$stage"
    service=yes
    sudo -n systemd-run --quiet --wait --pipe --collect --unit="$unit" --uid="$account" --gid="$account" \
        --working-directory="$stage/home" --property=RuntimeMaxSec="$visit_limit" --property=TimeoutStopSec=15s \
        --property=KillMode=control-group --property=MemoryMax=4G --property=MemorySwapMax=0 --property=TasksMax=256 \
        --property=CapabilityBoundingSet= --property=AmbientCapabilities= \
        --property=UMask=0077 --property=PrivateNetwork=yes --property=PrivateTmp=yes --property=NoNewPrivileges=yes \
        --property=ProtectSystem=strict --property=ProtectHome=yes --property=ReadWritePaths="$stage/home" \
        /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$stage/home" \
        XDG_CONFIG_HOME="$stage/home/config" XDG_DATA_HOME="$stage/home/.local/share" \
        XDG_CACHE_HOME="$stage/home/cache" XDG_STATE_HOME="$stage/home/state" XDG_RUNTIME_DIR="$stage/home/runtime" \
        GDK_BACKEND=x11 GTK_MODULES=atk-bridge \
        /usr/bin/dbus-run-session -- /usr/bin/xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
        /usr/bin/python3 -EsB "$stage/receipt_check.py" "${pins[@]}" \
        run "$stage/$(basename "$archive")" "$stage/package.json" \
        >"$reports/result.stdout" 2>"$reports/result.stderr"
)

# Accept the bounded report only after the account and service are gone.
set +e
run_route >"$reports/carrier.log" 2>&1
status=$?
set -e
test "$(sha256sum "$seed" | cut -d' ' -f1)" = "$seed_sha"
test "$(/usr/bin/python3 -IBS "$driver/receipt_inputs.py")" = "$bindings"
/usr/bin/python3 -EsB "$driver/receipt_check.py" "${pins[@]}" summarize "$reports/result.json" "$status"
