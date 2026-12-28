#!/bin/bash
# Admit one static ordered list and retain only the validated structural receipt.
set -euo pipefail
umask 077
ulimit -c 0
[[ $# == 0 && $GITHUB_EVENT_NAME == workflow_dispatch && $GITHUB_RUN_ATTEMPT == 1 ]]
[[ $GITHUB_REPOSITORY == Ejupi-Labs/kareero-harness && $GITHUB_REF == refs/heads/compare-the-native-list-with-its-own-synthetic-paragraphs ]]
[[ $GITHUB_WORKFLOW_REF == "$GITHUB_REPOSITORY/.github/workflows/linux-desktop.yml@$GITHUB_REF" ]]
[[ $GITHUB_WORKFLOW_SHA == "$GITHUB_SHA" && $GITHUB_SHA =~ ^[a-f0-9]{40}$ ]]
[[ $RUNNER_ENVIRONMENT == github-hosted && $RUNNER_OS == Linux && $RUNNER_ARCH == X64 ]]
[[ $(id -u) != 0 && $(uname -m) == x86_64 && $(pwd -P) == "$GITHUB_WORKSPACE" ]]
[[ $0 == "$GITHUB_WORKSPACE/tests/desktop-distribution/run_synthetic_list.sh" && $(realpath "$0") == "$0" ]]
grep -Fxq 'VERSION_ID="26.04"' /etc/os-release
grep -Fxq 'ID=ubuntu' /etc/os-release
reader=tests/desktop-distribution/synthetic_list.py
verify_sources() {
    [[ $(git rev-parse HEAD) == "$GITHUB_SHA" && $(git rev-parse HEAD^) == 118389b4458af4d4c0422585a6f502ca9ad40b5e ]]
    [[ -z $(git status --porcelain --untracked-files=all --ignored) ]]
    git diff --exit-code 92df36ba277b0d6f1ac13ddfd77d4f17a0bacda2 HEAD -- src src-tauri tests/desktop-distribution/installed_desktop_window.py
    git show "$GITHUB_SHA:$reader" | cmp -s - "$reader"
    sha256sum --strict -c --quiet - <<'FILES'
901d599d304eba86b44f880324880a759ed74c639ca9487f2eeabeb583ea929c  src/saved-cv-pair-view.ts
c64a5aae490734c14bd34631a6919bae4abdf1df79a722cc942bf16d3e79f1fe  src/goal-graphical-history.css
438dbf5396054e4655dc838e5ebeed52846426eb3e950cf4557f92f95729c911  tests/desktop-distribution/installed_desktop_window.py
FILES
}
versions() {
    dpkg-query -W -f='${Package} ${Version}\n' libwebkit2gtk-4.1-0 gir1.2-webkit2-4.1 python3-pyatspi at-spi2-core
}
verify_sources
workspace=$(mktemp -d "$RUNNER_TEMP/controlled-list.XXXXXXXXXX")
trap 'rm -rf -- "$workspace"' EXIT
versions >"$workspace/versions"
[[ $(wc -l <"$workspace/versions") == 4 ]]
[[ $(grep -Ec '^[a-z0-9.-]+ [a-zA-Z0-9:~+.-]{1,100}$' "$workspace/versions") == 4 ]]

verify_account() (
    set -euo pipefail
    account=kareero-list-check stage= unit= created=no uid= service=no
    stage_requested=no unit_absent=no
    record=$workspace/retired
    [[ ! -e $record && ! -L $record ]] || exit 97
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
            if [[ $stage =~ ^/var/lib/kareero-list\.[a-zA-Z0-9]{10}$ ]]; then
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
        printf 'synthetic-list %s\n' "$status" >"$record" || exit 97
        exit "$status"
    }
    trap cleanup EXIT
    for database in passwd group; do
        if getent "$database" "$account" >/dev/null; then exit 1; else test "$?" == 2; fi
    done
    stage_requested=yes
    stage=$(sudo -n mktemp -d /var/lib/kareero-list.XXXXXXXXXX)
    [[ $stage =~ ^/var/lib/kareero-list\.[a-zA-Z0-9]{10}$ ]]
    unit="kareero-list-${stage##*.}.service"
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
    group=$(id -g "$account")
    [[ $group =~ ^[1-9][0-9]*$ ]]
    sudo -n install -o root -m 0440 -g "$account" "$reader" "$stage/synthetic_list.py"
    sudo -n chgrp "$account" "$stage"
    sudo -n chmod 0750 "$stage"

    staged_file() {
        local file=$1 copy=$2 mode=$3
        sudo -n test -f "$copy"
        sudo -n test ! -L "$copy"
        [[ $(sudo -n stat -c '%u:%g:%a:%h' "$copy") == "0:$group:$mode:1" ]]
        sudo -n cmp -s "$file" "$copy"
    }
    verify_stage() {
        sudo -n test -d "$stage"
        sudo -n test ! -L "$stage"
        [[ $(sudo -n stat -c '%u:%g:%a' "$stage") == "0:$group:750" ]]
        [[ $(getent passwd "$account" | cut -d: -f3,4,6,7) == "$uid:$group:$stage/home:/usr/sbin/nologin" ]]
        staged_file "$reader" "$stage/synthetic_list.py" 440
    }
    verify_stage
    verify_sources
    service=yes
    code=0
    sudo -n systemd-run --quiet --wait --pipe --collect --unit="$unit" --uid="$account" --gid="$account" \
        --working-directory="$stage/home" --property=RuntimeMaxSec=85s --property=TimeoutStopSec=15s \
        --property=KillMode=control-group --property=MemoryMax=2G --property=MemorySwapMax=0 --property=TasksMax=256 \
        --property=UMask=0077 --property=PrivateNetwork=yes --property=PrivateTmp=yes --property=NoNewPrivileges=yes \
        --property=ProtectSystem=strict --property=ProtectHome=yes --property=ReadWritePaths="$stage/home" \
        --property="InaccessiblePaths=-/run/dbus -/run/user" --property=LimitCORE=0 \
        /usr/bin/env -i GDK_BACKEND=x11 PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$stage/home" PYTHONDONTWRITEBYTECODE=1 \
        XDG_CONFIG_HOME="$stage/home/config" XDG_DATA_HOME="$stage/home/.local/share" \
        XDG_CACHE_HOME="$stage/home/cache" XDG_STATE_HOME="$stage/home/state" XDG_RUNTIME_DIR="$stage/home/runtime" \
        /usr/bin/python3 -EsB "$stage/synthetic_list.py" observe </dev/null >"$workspace/result.json" || code=$?
    verify_stage
    validation=0
    /usr/bin/python3 -EsB "$reader" summarize "$workspace/result.json" "$code" >"$workspace/checked" || validation=$?
    [[ $code == "$validation" && ( $code == 0 || $code == 1 ) ]]
    cmp -s "$workspace/result.json" "$workspace/checked"
    exit "$code"
)

# Only the host can confirm retirement. Suppress every private process log.
set +e
verify_account >"$workspace/carrier" 2>&1
code=$?
set -e
if [[ ! -f $workspace/retired || -L $workspace/retired || ! -O $workspace/retired ]] ||
   ! printf 'synthetic-list %s\n' "$code" | cmp -s - "$workspace/retired"; then
    echo 'Private observation retirement unconfirmed.'
    exit 97
fi
verify_sources
versions | cmp -s - "$workspace/versions"
summary=0
/usr/bin/python3 -EsB "$reader" summarize "$workspace/result.json" "$code" >"$workspace/final" || summary=$?
[[ $code == "$summary" && ( $code == 0 || $code == 1 ) ]]
cmp -s "$workspace/checked" "$workspace/final"
printf 'Retired observation %s for product 92df36ba277b0d6f1ac13ddfd77d4f17a0bacda2\n' "$GITHUB_SHA"
cat "$workspace/versions" "$workspace/final"
exit "$summary"
