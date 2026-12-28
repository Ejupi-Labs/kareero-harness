#!/bin/bash
# Keep the verified ordinary archive available for the two cross-checks.
set -euo pipefail
umask 077
[[ "$#" == 2 || "$#" == 3 ]]
ordinary=$1
revision=$2
visit=${3:-}
run_campaign=no
driver=tests/desktop-distribution
[[ $GITHUB_EVENT_NAME == workflow_dispatch && $GITHUB_RUN_ATTEMPT == 1 && $CHECK_ENVIRONMENT == github-hosted ]]
[[ $GITHUB_REPOSITORY == Ejupi-Labs/kareero-harness ]]
case "$GITHUB_REF" in
    refs/heads/feature/verify-original-saved-cv)
        [[ "$#" == 2 || $visit == campaign-original ]] ;;
    refs/heads/feature/read-the-original-cv-in-a-saved-campaign-packet)
        [[ $visit == word-copy ]] ;;
    *) exit 1 ;;
esac
if [[ "$#" == 3 ]]; then run_campaign=yes; fi
[[ $RUNNER_ENVIRONMENT == github-hosted && $RUNNER_OS == Linux && $RUNNER_ARCH == X64 ]]
[[ $(id -u) != 0 && $(uname -m) == x86_64 && $EXPECTED_REVISION == "$revision" ]]
grep -Fxq 'VERSION_ID="26.04"' /etc/os-release
grep -Fxq 'ID=ubuntu' /etc/os-release
[[ $(realpath "$ordinary") == "$ordinary" && $ordinary == "$RUNNER_TEMP"/* ]]
[[ $revision =~ ^[a-f0-9]{40}$ && $revision == "$GITHUB_SHA" && $revision == "$(git rev-parse HEAD)" ]]
tree=$(git rev-parse 'HEAD^{tree}')
[[ $tree =~ ^[a-f0-9]{40}$ && "$PWD" == "$GITHUB_WORKSPACE" && -f $ordinary && ! -L $ordinary ]]
python3 -B -m unittest discover -s "$driver" -p 'test_*cv_workspace*.py'
python3 -B -m unittest discover -s "$driver" -p 'test_installed_workspace*.py'
python3 -B -m unittest discover -s "$driver" -p 'test_installed_desktop_resources.py'
if [[ $run_campaign == yes ]]; then
    python3 -B -m unittest discover -s "$driver" -p 'test_installed_campaign_cv*.py'
    if [[ $visit == word-copy ]]; then
        python3 -B -m unittest discover -s "$driver" -p 'test_installed_word*.py'
    fi
fi
workspace=$(mktemp -d "$RUNNER_TEMP/kareero-inspection.XXXXXXXXXX")
trap 'rm -rf -- "$workspace"' EXIT
output=$workspace/archive
mkdir "$output"
python3 -B tools/distribution/package_unix.py --product "$PWD" --output "$output" --cv-inspection-workspace
archives=("$output"/*.tar.gz)
[[ ${#archives[@]} == 1 && -f ${archives[0]} && ! -L ${archives[0]} ]]
archive=${archives[0]}
name=${archive##*/}
[[ $name =~ ^Kareero-[A-Za-z0-9.+-]+-linux-x86_64-[a-f0-9]{12}-cv-inspection-workspace\.tar\.gz$ ]]
receipt=$workspace/package.json
python3 -B "$driver/cv_workspace_archive.py" --product "$PWD" --revision "$revision" \
    --default-archive "$ordinary" --archive "$archive" >"$receipt" || { cat "$receipt"; exit 1; }
cat "$receipt"
digest=$(sha256sum "$archive" | cut -d' ' -f1)
ordinary_digest=$(sha256sum "$ordinary" | cut -d' ' -f1)
sources=()
for source in installed_cv_workspace.py cv_workspace_archive.py linux_package_smoke.py linux_installed.py; do
    sources+=("$driver/$source")
done
for source in installed_workspace_visit.py installed_desktop_resources.py installed_workspace_records.py installed_workspace_window.py installed_webkit_bridge.py; do
    sources+=("$driver/$source")
done
for source in ordinary_publication.py ordinary_publication_records.py case_results.py native_scope.py observe.py; do
    sources+=("tests/linux-saved-cv/$source")
done
bind_sources() {
    python3 -B "$driver/installed_workspace_visit.py" bindings "$PWD" "$revision" "$tree" "$archive" "$ordinary" "$receipt"
}
binding=$(bind_sources)
read -r -a pins <<<"$binding"
[[ ${#pins[@]} == 9 && ${pins[0]} == "$revision" && ${pins[1]} == "$tree" \
    && ${pins[2]} == "$digest" && ${pins[3]} == "$ordinary_digest" ]]
for pin in "${pins[@]:2}"; do [[ $pin =~ ^[a-f0-9]{64}$ ]]; done
verify_sources() {
    [[ $revision == "$(git rev-parse HEAD)" && $tree == "$(git rev-parse 'HEAD^{tree}')" ]]
    python3 -B - "$receipt" "$revision" "$tree" "$digest" "$ordinary_digest" <<'PY'
from pathlib import Path
import sys
sys.path.insert(0, "tests/desktop-distribution")
from cv_workspace_archive import inspection_inputs
from installed_cv_workspace import check_receipt
from linux_package_smoke import check, read_json, source_identity
path, revision, tree, digest, normal = sys.argv[1:]
data = read_json(Path(path).read_bytes())
check_receipt(data, revision, tree, data["archive"])
check(data["archive"]["sha256"] == digest and data["ordinary"]["sha256"] == normal, "Archive mismatch.")
actual, blobs = source_identity(Path.cwd(), revision)
check(actual == tree, "Changed checkout.")
inspection_inputs(Path.cwd(), revision, blobs)
PY
    echo "$digest  $archive" | sha256sum --strict -c --quiet -
    echo "$ordinary_digest  $ordinary" | sha256sum --strict -c --quiet -
    [[ $(bind_sources) == "$binding" ]]
}
verify_sources

verify_account() (
    set -euo pipefail
    # EXIT can run after function locals have expired on an external failure.
    # These variables belong to this isolated shell for its whole lifetime.
    mode=$1 account=kareero-cv-check stage= unit= created=no uid= service=no
    stage_requested=no unit_absent=no
    time_limit=180s memory=2G tasks=96
    arguments=()
    case_sources=("${sources[@]}")
    record=$workspace/$mode.retired
    [[ ! -e $record && ! -L $record ]] || exit 97
    if [[ $mode != passive ]]; then
        [[ $mode == create-workspace || $mode == continue-to-today || $mode == campaign-original || $mode == word-copy ]]
        time_limit=480s memory=4G tasks=256
    fi
    if [[ $mode == campaign-original || $mode == word-copy ]]; then
        [[ ${run_campaign:-no} == yes && $mode == "$visit" ]]
        time_limit=920s
        case_sources+=("${campaign_sources[@]}")
    fi
    cleanup() {
        local status=$? closed=yes
        trap - EXIT
        set +e
        if [[ $service == yes ]]; then
            sudo -n systemctl stop "$unit" >/dev/null 2>&1
            for _ in {1..20}; do
                if [[ $(sudo -n systemctl show -p LoadState --value "$unit" 2>/dev/null) == not-found ]]; then break; fi
                sleep 0.25
            done
            [[ $(sudo -n systemctl show -p LoadState --value "$unit" 2>/dev/null) == not-found ]] || closed=no
        fi
        if [[ $created == yes ]]; then
            [[ -n $uid && $(getent passwd "$account" | cut -d: -f3,6) == "$uid:$stage/home" ]] || closed=no
            sudo -n pgrep -u "$uid" >/dev/null 2>&1
            [[ $? == 1 ]] || closed=no
            if [[ $closed == yes ]]; then
                sudo -n /usr/sbin/userdel "$account" >/dev/null 2>&1 || closed=no
                for database in passwd group; do
                    getent "$database" "$account" >/dev/null
                    [[ $? == 2 ]] || closed=no
                done
                sudo -n pgrep -u "$uid" >/dev/null 2>&1
                [[ $? == 1 ]] || closed=no
            fi
        else
            for database in passwd group; do
                getent "$database" "$account" >/dev/null
                [[ $? == 2 ]] || closed=no
            done
        fi
        # A failed allocation may have left an unknown directory, and a unit
        # that was never established absent may belong to another invocation.
        if [[ $stage_requested == yes && ( -z $stage || $unit_absent != yes ) ]]; then
            closed=no
        fi
        if [[ $closed == yes && -n $stage ]]; then
            if [[ $stage =~ ^/var/lib/kareero-cv\.[a-zA-Z0-9]{10}$ ]]; then
                sudo -n rm -rf --one-file-system -- "$stage" >/dev/null 2>&1 || closed=no
                sudo -n test ! -e "$stage" || closed=no
                sudo -n test ! -L "$stage" || closed=no
            else
                closed=no
            fi
        fi
        if [[ $closed != yes ]]; then exit 97; fi
        # Only the host cleanup writes this fresh private proof, once, after
        # every retirement check. The guest receipt cannot substitute for it.
        set -o noclobber
        printf '%s %s\n' "$mode" "$status" >"$record" || exit 97
        exit "$status"
    }
    trap cleanup EXIT
    for database in passwd group; do
        if getent "$database" "$account" >/dev/null; then exit 1; else test "$?" == 2; fi
    done
    stage_requested=yes
    stage=$(sudo -n mktemp -d /var/lib/kareero-cv.XXXXXXXXXX)
    [[ $stage =~ ^/var/lib/kareero-cv\.[a-zA-Z0-9]{10}$ ]]
    unit="kareero-cv-${stage##*.}.service"
    [[ $(sudo -n systemctl show -p LoadState --value "$unit" 2>/dev/null) == not-found ]]
    unit_absent=yes
    sudo -n /usr/sbin/useradd --system --no-create-home --no-log-init --user-group \
        --home-dir "$stage/home" --shell /usr/sbin/nologin "$account"
    created=yes
    uid=$(id -u "$account")
    [[ $uid =~ ^[1-9][0-9]*$ ]]
    sudo -n install -d -m 0700 -o "$account" -g "$account" "$stage/home" \
        "$stage/home/.local" "$stage/home/.local/share" "$stage/home/config" "$stage/home/cache" \
        "$stage/home/state" "$stage/home/runtime"
    for source in "${case_sources[@]}"; do
        sudo -n install -o root -m 0440 -g "$account" "$source" "$stage/${source##*/}"
    done
    sudo -n install -o root -m 0440 -g "$account" "$archive" "$stage/$name"
    sudo -n install -o root -m 0440 -g "$account" "$receipt" "$stage/package.json"
    if [[ $mode == campaign-original || $mode == word-copy ]]; then
        printf '%s\n' "$uid" >"$workspace/source-input-account"
        sudo -n install -o root -m 0440 -g "$account" "$workspace/source-input-account" "$stage/source-input-account"
        sudo -n install -o root -m 0550 -g "$account" "$native" "$stage/source-input-native"
    fi
    sudo -n chgrp "$account" "$stage"
    sudo -n chmod 0750 "$stage"
    verify_stage() {
        local expected_group
        expected_group=$(id -g "$account")
        sudo -n test -d "$stage"
        sudo -n test ! -L "$stage"
        [[ $(sudo -n stat -c '%u:%g:%a' "$stage") == "0:$expected_group:750" ]]
        for source in "${case_sources[@]}"; do
            sudo -n test -f "$stage/${source##*/}"
            sudo -n test ! -L "$stage/${source##*/}"
            [[ $(sudo -n stat -c '%u:%g:%a:%h' "$stage/${source##*/}") == "0:$expected_group:440:1" ]]
            sudo -n cmp -s "$source" "$stage/${source##*/}"
        done
        for path in "$stage/$name" "$stage/package.json"; do
            sudo -n test -f "$path"
            sudo -n test ! -L "$path"
            [[ $(sudo -n stat -c '%u:%g:%a:%h' "$path") == "0:$expected_group:440:1" ]]
        done
        sudo -n cmp -s "$archive" "$stage/$name"
        sudo -n cmp -s "$receipt" "$stage/package.json"
        if [[ $mode == campaign-original || $mode == word-copy ]]; then
            for path in source-input-account source-input-native; do
                sudo -n test -f "$stage/$path"
                sudo -n test ! -L "$stage/$path"
            done
            [[ $(sudo -n stat -c '%u:%g:%a:%h' "$stage/source-input-account") == "0:$expected_group:440:1" ]]
            [[ $(sudo -n stat -c '%u:%g:%a:%h' "$stage/source-input-native") == "0:$expected_group:550:1" ]]
            sudo -n cmp -s "$workspace/source-input-account" "$stage/source-input-account"
            sudo -n cmp -s "$native" "$stage/source-input-native"
            [[ $(sha256sum "$native" | cut -d' ' -f1) == "$native_digest" ]]
        fi
    }
    verify_stage
    if [[ $mode == passive ]]; then
        arguments=("$stage/installed_cv_workspace.py" run "$stage/$name" "$stage/package.json" "$revision" "$tree" "$digest")
    elif [[ $mode == campaign-original || $mode == word-copy ]]; then
        arguments=("$stage/installed_campaign_cv_visit.py" run "$stage/$name" "$stage/package.json" "${campaign_pins[@]}")
    else
        arguments=("$stage/installed_workspace_visit.py" run "$stage/$name" "$stage/package.json" "${pins[@]}" "$mode")
    fi
    service=yes
    sudo -n systemd-run --quiet --wait --pipe --collect --unit="$unit" --uid="$account" --gid="$account" \
        --working-directory="$stage/home" --property=RuntimeMaxSec="$time_limit" --property=TimeoutStopSec=15s \
        --property=KillMode=control-group --property=MemoryMax="$memory" --property=MemorySwapMax=0 --property=TasksMax="$tasks" \
        --property=UMask=0077 --property=PrivateNetwork=yes --property=PrivateTmp=yes --property=NoNewPrivileges=yes \
        --property=ProtectSystem=strict --property=ProtectHome=yes --property=ReadWritePaths="$stage/home" \
        /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$stage/home" PYTHONDONTWRITEBYTECODE=1 \
        XDG_CONFIG_HOME="$stage/home/config" XDG_DATA_HOME="$stage/home/.local/share" \
        XDG_CACHE_HOME="$stage/home/cache" XDG_STATE_HOME="$stage/home/state" XDG_RUNTIME_DIR="$stage/home/runtime" \
        /usr/bin/python3 -EsB "${arguments[@]}" >"$workspace/$mode.result.json"
    verify_stage
)
retirement_proven() {
    local mode=$1 status=$2 record=$workspace/$1.retired
    [[ -f $record && ! -L $record && -O $record ]] &&
        printf '%s %s\n' "$mode" "$status" | cmp -s -- - "$record"
}

set +e
verify_account passive >"$workspace/passive.carrier.log" 2>&1
code=$?
set -e
retirement_proven passive "$code" || code=97
verify_sources
summary=0
python3 -B "$driver/installed_cv_workspace.py" summarize "$workspace/passive.result.json" "$code" "$revision" "$tree" "$digest" || summary=$?
[[ $code == 0 ]] || exit "$code"
[[ $summary == 0 ]] || exit "$summary"

# The passive account is gone. Each subsequent service installs the exact same
# optional archive in a fresh account and admits one ordinary first choice.
status=0
for mode in create-workspace continue-to-today; do
    code=97
    if [[ $status != 97 ]]; then
        set +e
        verify_account "$mode" >"$workspace/$mode.carrier.log" 2>&1
        code=$?
        set -e
        retirement_proven "$mode" "$code" || code=97
        verify_sources
    fi
    summary=0
    python3 -B "$driver/installed_workspace_visit.py" summarize "$workspace/$mode.result.json" "$code" "${pins[@]}" "$mode" || summary=$?
    if [[ $code == 97 ]]; then
        status=97
    elif [[ $code != 0 || $summary != 0 ]]; then
        status=1
    fi
done

if [[ ${run_campaign:-no} == yes && $status == 0 ]]; then
    campaign_sources=("$driver/installed_campaign_cv_visit.py" "$driver/installed_campaign_cv_records.py"
                      "$driver/installed_campaign_cv_window.py" tests/linux-saved-cv/published_save_records.py)
    variant=()
    if [[ $visit == word-copy ]]; then
        variant=(word-copy)
        campaign_sources+=("$driver/installed_word_folder.py" "$driver/installed_word_copy_records.py"
                           "$driver/installed_word_copy_window.py" "$driver/installed_word_copy_visit.py")
    fi
    [[ -z $(git status --porcelain --untracked-files=all) ]]
    export CARGO_TARGET_DIR="$PWD/src-tauri/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
    cargo metadata --manifest-path "$PWD/src-tauri/Cargo.toml" --locked --no-deps --format-version 1 >"$workspace/source-metadata.json"
    cargo test --manifest-path "$PWD/src-tauri/Cargo.toml" --locked --package kareero --lib --no-run \
        --message-format=json >"$workspace/source-build.jsonl" 2>"$workspace/source-build.log"
    python3 -B tests/linux-saved-cv/select_artifact.py "$workspace/source-metadata.json" "$workspace/source-build.jsonl" \
        "$PWD/src-tauri/Cargo.toml" "$CARGO_TARGET_DIR" >"$workspace/source-selected"
    mapfile -t selection <"$workspace/source-selected"
    [[ ${#selection[@]} == 2 && ${selection[1]} =~ ^[a-f0-9]{64}$ ]]
    native=${selection[0]}; native_digest=${selection[1]}
    "$native" 'campaign::installed_source_input::tests::' --test-threads=1 >"$workspace/source-tests.log" 2>&1
    grep -Eq '^test result: ok\. 4 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out;' "$workspace/source-tests.log"
    [[ -z $(git status --porcelain --untracked-files=all) ]]
    campaign_bindings() {
        python3 -B "$driver/installed_campaign_cv_visit.py" bindings "$PWD" "$revision" "$tree" "$archive" "$ordinary" "$receipt" "$native" "${variant[@]}"
    }
    campaign_binding=$(campaign_bindings)
    read -r -a campaign_pins <<<"$campaign_binding"
    [[ ${#campaign_pins[@]} == "$((11 + ${#variant[@]}))" && ${campaign_pins[10]} == "$native_digest"
        && ${campaign_pins[11]:-} == "${variant[0]:-}"
        && "${campaign_pins[*]:0:9}" == "${pins[*]}" ]]
    verify_sources
    [[ $(campaign_bindings) == "$campaign_binding" ]]
    set +e
    verify_account "$visit" >"$workspace/$visit.carrier.log" 2>&1
    code=$?
    set -e
    retirement_proven "$visit" "$code" || code=97
    verify_sources
    [[ $(campaign_bindings) == "$campaign_binding" ]]
    summary=0
    python3 -B "$driver/installed_campaign_cv_visit.py" summarize "$workspace/$visit.result.json" "$code" "${campaign_pins[@]}" || summary=$?
    if [[ $code == 97 ]]; then status=97; elif [[ $code != 0 || $summary != 0 ]]; then status=1; fi
fi
exit "$status"
