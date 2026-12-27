#!/usr/bin/env bash
# Run the ordinary installed applicant journeys under separate disposable logins.
set -euo pipefail
umask 077

if [[ $# != 4 && $# != 5 && $# != 6 ]]; then exit 2; fi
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
pins = [data["archive"]["sha256"], data["members"]["kareero"]["sha256"]]
if not all(re.fullmatch(r"[a-f0-9]{64}", pin) for pin in pins):
    raise SystemExit(1)
print(*pins)
PY
)
read -r archive_sha desktop_sha <<<"$package_pins"
test "$(sha256sum "$archive" | cut -d' ' -f1)" = "$archive_sha"
pins=(--sourceRevision "$revision" --tree "$tree" --archiveSha256 "$archive_sha" --desktopSha256 "$desktop_sha")

prefix=kareero-writing
sources=(installed_applicant_check.py installed_applicant_window.py linux_package_smoke.py linux_installed.py)
if (( $# >= 5 )); then
    test "${GITHUB_REPOSITORY:-}" = Ejupi-Labs/kareero-harness
    test "${GITHUB_EVENT_NAME:-}" = workflow_dispatch
    test "${GITHUB_SHA:-}" = "$revision"
    if [[ $# == 6 ]]; then
        test "${GITHUB_RUN_ATTEMPT:-}" = 1
        test "${GITHUB_WORKFLOW_SHA:-}" = "$revision"
        test "$(git -C "$driver" rev-parse --verify HEAD)" = "$revision"
        test "$(git -C "$driver" rev-parse --verify 'HEAD^{tree}')" = "$tree"
        if [[ "$6" == --priorities ]]; then
            test "${GITHUB_REF:-}" = refs/heads/feature/compare-a-followed-company-against-this-goal
            sources+=(installed_company_priorities_window.py)
            company_route=company-priorities
            summary=summarize-priorities
        elif [[ "$6" == --application-history ]]; then
            test "${GITHUB_REF:-}" = refs/heads/feature/remember-an-open-application-i-made-elsewhere
            sources+=(installed_application_history_window.py)
            company_route=company-application-history
            summary=summarize-application-history
        else
            exit 2
        fi
    else
        test "${GITHUB_REF:-}" = refs/heads/feature/prepare-a-personal-application-without-an-advertised-job
        company_route=company-draft
        summary=summarize-drafts
    fi
    prefix=kareero-draft
    actor=$(realpath -e "$5")
    [[ "$actor" =~ ^.*/target/debug/deps/kareero_lib-[a-f0-9]+$ && -f "$actor" && -x "$actor" ]]
    fixture_sha=$(sha256sum "$actor" | cut -d' ' -f1)
    pins+=(--fixtureSha256 "$fixture_sha")
    sources+=(installed_company_draft_check.py installed_company_draft_window.py)
fi

reports=$(mktemp -d "${RUNNER_TEMP:?}/kareero-writing-reports.XXXXXXXXXX")
trap 'rm -rf -- "$reports"' EXIT

run_route() (
    set -euo pipefail
    # The private subshell outlives function locals on a redirected external failure.
    route=$1 account=$2 stage= unit= created=no uid= service=no
    expected_stage="^/var/lib/$prefix\\.[a-zA-Z0-9]{10}$"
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
                        /usr/bin/python3 -EsB "$stage/installed_applicant_check.py" "${pins[@]}" recover "$route" \
                        >"$reports/$route.json" 2>"$reports/$route.recovery.stderr"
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
        if [[ "$closed" == yes && "$stage" =~ $expected_stage ]]; then
            sudo -n rm -rf --one-file-system -- "$stage" >/dev/null 2>&1 || closed=no
        fi
        if [[ "$closed" != yes ]]; then exit 97; fi
        exit "$status"
    }

    if getent passwd "$account" >/dev/null || getent group "$account" >/dev/null; then exit 1; fi
    stage=$(sudo -n mktemp -d "/var/lib/$prefix.XXXXXXXXXX")
    [[ "$stage" =~ $expected_stage ]]
    unit="$prefix-${stage##*.}.service"
    sudo -n /usr/sbin/useradd --system --no-create-home --no-log-init --user-group \
        --home-dir "$stage/home" --shell /usr/sbin/nologin "$account"
    created=yes
    uid=$(id -u "$account")
    [[ "$uid" =~ ^[1-9][0-9]*$ ]]
    sudo -n install -d -m 0700 -o "$account" -g "$account" "$stage/home" \
        "$stage/home/.local" "$stage/home/.local/share" "$stage/home/config" "$stage/home/cache" \
        "$stage/home/state" "$stage/home/runtime"
    if [[ "$route" == company-draft || "$route" == company-priorities || "$route" == company-application-history ]]; then
        sudo -n install -m 0550 -g "$account" "$actor" "$stage/company-fixture"
    fi
    for source in "${sources[@]}"; do
        sudo -n install -m 0440 -g "$account" "$driver/$source" "$stage/$source"
    done
    sudo -n install -m 0440 -g "$account" "$archive" "$stage/$(basename "$archive")"
    sudo -n install -m 0440 -g "$account" "$package_receipt" "$stage/package.json"
    sudo -n chgrp "$account" "$stage"
    sudo -n chmod 0750 "$stage"
    service=yes
    sudo -n systemd-run --quiet --wait --pipe --collect --unit="$unit" --uid="$account" --gid="$account" \
        --working-directory="$stage/home" --property=RuntimeMaxSec=480s --property=TimeoutStopSec=15s \
        --property=KillMode=control-group --property=MemoryMax=4G --property=TasksMax=256 \
        --property=UMask=0077 --property=PrivateNetwork=yes --property=PrivateTmp=yes --property=NoNewPrivileges=yes \
        --property=ProtectSystem=strict --property=ProtectHome=yes --property=ReadWritePaths="$stage/home" \
        /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$stage/home" \
        XDG_CONFIG_HOME="$stage/home/config" XDG_DATA_HOME="$stage/home/.local/share" \
        XDG_CACHE_HOME="$stage/home/cache" XDG_STATE_HOME="$stage/home/state" XDG_RUNTIME_DIR="$stage/home/runtime" \
        GDK_BACKEND=x11 GTK_MODULES=atk-bridge \
        /usr/bin/dbus-run-session -- /usr/bin/xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
        /usr/bin/python3 -EsB "$stage/installed_applicant_check.py" "${pins[@]}" \
        run "$route" "$stage/$(basename "$archive")" "$stage/package.json" \
        >"$reports/$route.stdout" 2>"$reports/$route.stderr"
)

if [[ "$prefix" == kareero-draft ]]; then
    # Keep raw output private and report only after the account has been retired.
    set +e
    run_route "$company_route" kareero-company-draft >"$reports/draft-carrier.log" 2>&1
    draft_status=$?
    set -e
    python3 -B "$driver/installed_applicant_check.py" "${pins[@]}" "$summary" \
        "$reports/$company_route.json" "$draft_status"
    exit 0
fi

# The second route must execute even when the first package, launch or product check is held.
set +e
run_route first-launch kareero-writing-blank >"$reports/blank-carrier.log" 2>&1
blank_status=$?
run_route existing-fact kareero-writing-fact >"$reports/fact-carrier.log" 2>&1
fact_status=$?
set -e
summary_options=()
if [[ ${GITHUB_REPOSITORY:-} == Ejupi-Labs/kareero-harness && ${GITHUB_EVENT_NAME:-} == workflow_dispatch &&
      ${GITHUB_REF:-} == refs/heads/feature/prepare-a-personal-application-without-an-advertised-job &&
      ${GITHUB_SHA:-} == "$revision" ]]; then
    summary_options+=(--independent-company)
fi
python3 -B "$driver/installed_applicant_check.py" "${pins[@]}" summarize \
    "$reports/first-launch.json" "$blank_status" "$reports/existing-fact.json" "$fact_status" "${summary_options[@]}"
