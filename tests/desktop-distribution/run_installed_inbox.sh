#!/usr/bin/env bash
# Verify an installed browser journey in a fresh ordinary desktop account.
set -euo pipefail
umask 077

if [[ $# != 4 && ( $# != 5 || ( ${5:-} != documents && ${5:-} != attachments && ${5:-} != first-fact-attachments && ${5:-} != first-fact-attachment-handback && ${5:-} != saved-search && ${5:-} != saved-search-word-export ) ) && ( $# != 6 || ${5:-} != firefox || ${6:-} != /* ) ]]; then exit 2; fi
# Reserve the fourth application window only for the two saved-search routes.
# Only Firefox needs the independent browser's larger task allowance.
visit_limit=480s
task_limit=256
if [[ ${5:-} == first-fact-attachment-handback ]]; then visit_limit=720s; fi
if [[ ${5:-} == firefox ]]; then task_limit=768; fi
if [[ ${5:-} == saved-search || ${5:-} == saved-search-word-export ]]; then visit_limit=960s; fi
if [[ ${5:-} == saved-search-word-export ]]; then
    test "${GITHUB_EVENT_NAME:-}" = workflow_dispatch
    test "${GITHUB_REPOSITORY:-}" = Ejupi-Labs/kareero-harness
fi
readonly visit_limit task_limit
extra_sources=()
run_options=()
archive=$(realpath "$1")
package_receipt=$(realpath "$2")
revision=$3
tree=$4
driver=$(realpath "$(dirname "$0")")
[[ "$revision" =~ ^[a-f0-9]{40}$ && "$tree" =~ ^[a-f0-9]{40}$ ]]
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" != 0
test "$(uname -m)" = x86_64

package_pins=$(python3 -B - "$package_receipt" "$revision" "$tree" <<'PY'
import json, re, sys
from pathlib import Path
data = json.loads(Path(sys.argv[1]).read_bytes())
if (data["schema"], data["outcome"], data["sourceRevision"], data["tree"], data["platform"], data["variant"]) != (
        "current-linux-package-v1", "PASS", sys.argv[2], sys.argv[3], "linux-x86_64", "default"):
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

if [[ $# == 5 ]]; then
    pins+=("--$5")
    extra_sources=(installed_capture_records.py installed_capture_window.py installed_packet_check.py installed_packet_records.py)
elif [[ $# == 6 ]]; then
    # This route has an independent, explicitly dispatched comparison scope.
    test "${GITHUB_REPOSITORY:-}" = Ejupi-Labs/kareero-harness
    test "${GITHUB_EVENT_NAME:-}" = workflow_dispatch
    test "${GITHUB_REF:-}" = refs/heads/feature/recover-a-firefox-listing-in-the-chosen-goal
    test "${GITHUB_RUN_ATTEMPT:-}" = 1
    test "${GITHUB_SHA:-}" = "$revision"
    test "$(git -C "$driver" rev-parse HEAD)" = "$revision"
    test "$(git -C "$driver" rev-parse 'HEAD^{tree}')" = "$tree"
    harness_status=$(git -C "$driver" status --porcelain --untracked-files=all)
    test -z "$harness_status"
    output=$6
    [[ "$output" == /* && "$output" == "$(realpath -e "$output")" && -d "$output" ]]
    extension="$output/addon"
    xpi="$output/paired/kareero-firefox-paired.xpi"
    node=$(realpath -e "$(command -v node)" 2>/dev/null) || { echo 'firefox-assets-node' >&2; exit 1; }
    firefox_command=$(command -v firefox) || { echo 'firefox-assets-program' >&2; exit 1; }
    firefox=$(python3 -B "$driver/installed_firefox_assets.py" resolve-firefox "$firefox_command")
    firefox_assets=$(python3 -B "$driver/installed_firefox_assets.py" "$extension" "$xpi" "$node" "$firefox")
    pins+=(--firefox-assets "$firefox_assets")
    run_options=(--firefox "$firefox")
    extra_sources=(installed_firefox_assets.py installed_firefox_listing.py installed_firefox_popup.py installed_firefox_visit.py)
fi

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
                        /usr/bin/python3 -EsB "$stage/installed_inbox_check.py" "${pins[@]}" recover \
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
    for source in installed_webkit_bridge.py installed_form_reader.py installed_packet_question.py installed_first_fact.py installed_inbox_check.py installed_desktop_window.py installed_inbox_window.py installed_inbox_receipts.py linux_package_smoke.py linux_installed.py "${extra_sources[@]}"; do
        sudo -n install -m 0440 -g "$account" "$driver/$source" "$stage/$source"
    done
    sudo -n install -m 0440 -g "$account" "$archive" "$stage/$(basename "$archive")"
    sudo -n install -m 0440 -g "$account" "$package_receipt" "$stage/package.json"
    if [[ ${#run_options[@]} != 0 ]]; then
        sudo -n install -d -m 0750 -g "$account" "$stage/tools" "$stage/src"
        sudo -n install -m 0440 -g "$account" "$xpi" "$stage/kareero-firefox-paired.xpi"
        sudo -n install -m 0440 -g "$account" "$extension/tools/serve-listing-preview.mjs" "$stage/tools/serve-listing-preview.mjs"
        sudo -n install -m 0440 -g "$account" "$extension/src/listing.mjs" "$stage/src/listing.mjs"
        sudo -n install -m 0550 -g "$account" "$node" "$stage/node"
    fi
    sudo -n chgrp "$account" "$stage"
    sudo -n chmod 0750 "$stage"
    service=yes
    sudo -n systemd-run --quiet --wait --pipe --collect --unit="$unit" --uid="$account" --gid="$account" \
        --working-directory="$stage/home" --property=RuntimeMaxSec="$visit_limit" --property=TimeoutStopSec=15s \
        --property=KillMode=control-group --property=MemoryMax=4G --property=TasksMax="$task_limit" \
        --property=UMask=0077 --property=PrivateNetwork=yes --property=PrivateTmp=yes --property=NoNewPrivileges=yes \
        --property=ProtectSystem=strict --property=ProtectHome=yes --property=ReadWritePaths="$stage/home" \
        /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$stage/home" \
        XDG_CONFIG_HOME="$stage/home/config" XDG_DATA_HOME="$stage/home/.local/share" \
        XDG_CACHE_HOME="$stage/home/cache" XDG_STATE_HOME="$stage/home/state" XDG_RUNTIME_DIR="$stage/home/runtime" \
        GDK_BACKEND=x11 GTK_MODULES=atk-bridge \
        /usr/bin/dbus-run-session -- /usr/bin/xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
        /usr/bin/python3 -EsB "$stage/installed_inbox_check.py" "${pins[@]}" \
        run "$stage/$(basename "$archive")" "$stage/package.json" "${run_options[@]}" \
        >"$reports/result.stdout" 2>"$reports/result.stderr"
)

# Accept the bounded report only after the account and service are gone.
set +e
run_route >"$reports/carrier.log" 2>&1
status=$?
set -e
python3 -B "$driver/installed_inbox_check.py" "${pins[@]}" summarize "$reports/result.json" "$status"
