#!/bin/bash
# Keep the verified ordinary archive available for the two cross-checks.
set -euo pipefail
umask 077
test "$#" = 2
ordinary=$1
revision=$2
driver=tests/desktop-distribution
[[ $GITHUB_EVENT_NAME == workflow_dispatch && $GITHUB_RUN_ATTEMPT == 1 && $CHECK_ENVIRONMENT == github-hosted ]]
[[ $GITHUB_REPOSITORY == Ejupi-Labs/kareero-harness && $GITHUB_REF == refs/heads/feature/verify-original-saved-cv ]]
[[ $revision =~ ^[a-f0-9]{40}$ && $revision == "$GITHUB_SHA" && $revision == "$(git rev-parse HEAD)" ]]
tree=$(git rev-parse 'HEAD^{tree}')
[[ $tree =~ ^[a-f0-9]{40}$ && "$PWD" == "$GITHUB_WORKSPACE" && -f $ordinary && ! -L $ordinary ]]
python3 -B -m unittest discover -s "$driver" -p 'test_*cv_workspace*.py'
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
}
verify_sources

verify_account() (
    set -euo pipefail
    local account=kareero-cv-check stage= unit= created=no uid= service=no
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
            fi
        fi
        if [[ $closed == yes && $stage =~ ^/var/lib/kareero-cv\.[a-zA-Z0-9]{10}$ ]]; then
            sudo -n rm -rf --one-file-system -- "$stage" >/dev/null 2>&1 || closed=no
            sudo -n test ! -e "$stage" || closed=no
        fi
        if [[ $closed != yes ]]; then exit 97; fi
        exit "$status"
    }
    trap cleanup EXIT
    for database in passwd group; do
        if getent "$database" "$account" >/dev/null; then exit 1; else test "$?" == 2; fi
    done
    stage=$(sudo -n mktemp -d /var/lib/kareero-cv.XXXXXXXXXX)
    [[ $stage =~ ^/var/lib/kareero-cv\.[a-zA-Z0-9]{10}$ ]]
    unit="kareero-cv-${stage##*.}.service"
    sudo -n /usr/sbin/useradd --system --no-create-home --no-log-init --user-group \
        --home-dir "$stage/home" --shell /usr/sbin/nologin "$account"
    created=yes
    uid=$(id -u "$account")
    [[ $uid =~ ^[1-9][0-9]*$ ]]
    sudo -n install -d -m 0700 -o "$account" -g "$account" "$stage/home" \
        "$stage/home/.local" "$stage/home/.local/share" "$stage/home/config" "$stage/home/cache" \
        "$stage/home/state" "$stage/home/runtime"
    for source in installed_cv_workspace.py cv_workspace_archive.py linux_package_smoke.py linux_installed.py; do
        sudo -n install -m 0440 -g "$account" "$driver/$source" "$stage/$source"
        sudo -n cmp -s "$driver/$source" "$stage/$source"
    done
    sudo -n install -m 0440 -g "$account" "$archive" "$stage/$name"
    sudo -n install -m 0440 -g "$account" "$receipt" "$stage/package.json"
    sudo -n cmp -s "$receipt" "$stage/package.json"
    sudo -n chgrp "$account" "$stage"
    sudo -n chmod 0750 "$stage"
    service=yes
    sudo -n systemd-run --quiet --wait --pipe --collect --unit="$unit" --uid="$account" --gid="$account" \
        --working-directory="$stage/home" --property=RuntimeMaxSec=180s --property=TimeoutStopSec=15s \
        --property=KillMode=control-group --property=MemoryMax=2G --property=MemorySwapMax=0 --property=TasksMax=96 \
        --property=UMask=0077 --property=PrivateNetwork=yes --property=PrivateTmp=yes --property=NoNewPrivileges=yes \
        --property=ProtectSystem=strict --property=ProtectHome=yes --property=ReadWritePaths="$stage/home" \
        /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$stage/home" PYTHONDONTWRITEBYTECODE=1 \
        XDG_CONFIG_HOME="$stage/home/config" XDG_DATA_HOME="$stage/home/.local/share" \
        XDG_CACHE_HOME="$stage/home/cache" XDG_STATE_HOME="$stage/home/state" XDG_RUNTIME_DIR="$stage/home/runtime" \
        /usr/bin/python3 -EsB "$stage/installed_cv_workspace.py" run "$stage/$name" "$stage/package.json" \
        "$revision" "$tree" "$digest" >"$workspace/result.json"
)
set +e
verify_account >"$workspace/carrier.log" 2>&1
code=$?
set -e
verify_sources
python3 -B "$driver/installed_cv_workspace.py" summarize "$workspace/result.json" "$code" "$revision" "$tree" "$digest"
exit "$code"
