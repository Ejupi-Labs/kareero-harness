#!/bin/bash
# A separate temporary ordinary account, profile and network for each starting entry.
set -euo pipefail
umask 077
export PATH=/usr/bin:/bin
# Only the supervised reader can contribute a record. Account and desktop
# diagnostics are never accepted as part of that record.
exec 3>&1 1>/dev/null
trap 'exit 71' EXIT
trap 'exit 70' HUP INT TERM
phase=71
[[ $# == 6 && ( $1 == opportunities || $1 == agent ) ]]
[[ $3 =~ ^[0-9a-f]{40}$ && $4 =~ ^[0-9a-f]{40}$ && $5 =~ ^[0-9a-f]{64}$ && $6 =~ ^[0-9a-f]{64}$ ]]
[[ $CHECK_ENVIRONMENT == github-hosted && $GITHUB_EVENT_NAME == workflow_dispatch && $GITHUB_RUN_ATTEMPT == 1 ]]
[[ $GITHUB_REPOSITORY == Ejupi-Labs/kareero-harness && $KAREERO_HISTORICAL_CHECK == installed-retained-search ]]
[[ $GITHUB_REF == refs/heads/feature/retain-the-first-response-on-the-original-search-budget ]]
[[ $GITHUB_WORKFLOW_SHA == "$GITHUB_SHA" && $(git rev-parse HEAD) == "$GITHUB_SHA" && $(id -u) != 0 ]]
origin=$1
archive=$2
filename=$(basename -- "$archive")
[[ $filename =~ ^Kareero-[0-9]+\.[0-9]+\.[0-9]+-linux-x86_64-[a-f0-9]{12}\.tar\.gz$ ]]
[[ -f $archive && ! -L $archive && $(sha256sum "$archive" | cut -d' ' -f1) == "$5" ]]
driver=$(realpath "$(dirname "$0")")
account=kareero-search-trial
stage= uid= unit= created=no started=no
cleanup() {
    local status=$? closed=yes
    trap - EXIT
    trap '' HUP INT TERM
    set +e
    if [[ $started == yes ]]; then
        sudo -n systemctl stop "$unit" >/dev/null 2>&1
        for _ in {1..50}; do
            if [[ $(sudo -n systemctl show -p LoadState --value "$unit") == not-found ]]; then break; fi
            sleep .1
        done
        [[ $(sudo -n systemctl show -p LoadState --value "$unit") == not-found ]] || closed=no
    fi
    if [[ $created == yes ]]; then
        if [[ $uid =~ ^[1-9][0-9]*$ && $(getent passwd "$account" | cut -d: -f3,6) == "$uid:$stage/home" ]]; then
            sudo -n pgrep -u "$uid" >/dev/null
            if [[ $? == 1 ]]; then
                sudo -n /usr/sbin/userdel "$account" || closed=no
                if getent passwd "$account" >/dev/null || getent group "$account" >/dev/null; then closed=no; fi
            else
                closed=no
            fi
        else
            closed=no
        fi
    fi
    if [[ $stage =~ ^/var/lib/kareero-search\.[a-zA-Z0-9]{10}$ && $closed == yes ]]; then
        sudo -n rm -rf --one-file-system -- "$stage" || closed=no
        [[ ! -e $stage && ! -L $stage ]] || closed=no
    fi
    if [[ $closed != yes || $status == 70 ]]; then exit 70; fi
    if [[ $phase != 0 ]]; then exit "$phase"; fi
    exit "$status"
}
trap cleanup EXIT
if getent passwd "$account" >/dev/null || getent group "$account" >/dev/null; then exit 1; fi
phase=72
stage=$(sudo -n mktemp -d /var/lib/kareero-search.XXXXXXXXXX)
[[ $stage =~ ^/var/lib/kareero-search\.[a-zA-Z0-9]{10}$ ]]
unit="kareero-search-${stage##*.}.service"
sudo -n /usr/sbin/useradd --system --no-create-home --no-log-init --user-group \
    --home-dir "$stage/home" --shell /usr/sbin/nologin "$account"
created=yes
uid=$(id -u "$account")
[[ $uid =~ ^[1-9][0-9]*$ ]]
phase=73
sudo -n install -d -m 0700 -o "$account" -g "$account" "$stage/home" "$stage/home/.local" \
    "$stage/home/.local/share" "$stage/home/config" "$stage/home/cache" "$stage/home/state" "$stage/home/runtime"
for source in "$driver"/*.py "$driver/../desktop-distribution/"{linux_package_smoke,linux_installed}.py; do
    name=$(basename "$source")
    if [[ $name == test_* || $name == controlled_build.py || $name == controlled_package.py ||
          $name == qualification_sources.py ]]; then continue; fi
    [[ -f $source && ! -L $source && $name =~ ^[a-z_]+\.py$ ]]
    sudo -n install -m 0440 -g "$account" "$source" "$stage/$name"
    [[ $(sudo -n sha256sum "$stage/$name" | cut -d' ' -f1) == "$(sha256sum "$source" | cut -d' ' -f1)" ]]
done
sudo -n install -m 0440 -g "$account" "$archive" "$stage/$filename"
# Keep the ordinary session policy, with its one socket in the new user's runtime directory.
printf '%s\n' '#!/bin/sh' 'exec /usr/bin/dbus-daemon "$@" --address="unix:path=$XDG_RUNTIME_DIR/bus"' \
    | sudo -n tee "$stage/isolated-bus" >/dev/null
sudo -n chgrp "$account" "$stage/isolated-bus"
sudo -n chmod 0550 "$stage/isolated-bus"
sudo -n chgrp "$account" "$stage"
sudo -n chmod 0750 "$stage"
phase=74
started=yes
set +e
sudo -n systemd-run --quiet --wait --pipe --collect --unit="$unit" --uid="$account" --gid="$account" \
    --working-directory="$stage/home" --property=RuntimeMaxSec=660s --property=TimeoutStopSec=15s \
    --property=KillMode=control-group --property=MemoryMax=4G --property=TasksMax=256 \
    --property=TemporaryFileSystem=/run:ro \
    --property=UMask=0077 --property=PrivateNetwork=yes --property=PrivateTmp=yes --property=NoNewPrivileges=yes \
    --property=ProtectSystem=strict --property=ProtectHome=yes --property=ReadWritePaths="$stage/home" \
    /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$stage/home" \
    XDG_CONFIG_HOME="$stage/home/config" XDG_DATA_HOME="$stage/home/.local/share" \
    XDG_CACHE_HOME="$stage/home/cache" XDG_STATE_HOME="$stage/home/state" XDG_RUNTIME_DIR="$stage/home/runtime" \
    GDK_BACKEND=x11 GTK_MODULES=atk-bridge \
    /usr/bin/python3 -EsB "$stage/isolated_report.py" "$origin" "$stage/$filename" "$3" "$4" "$5" "$6" \
    </dev/null | head -c 1025 >&3
pipeline=("${PIPESTATUS[@]}")
set -e
[[ ${#pipeline[@]} == 2 && ${pipeline[1]} == 0 ]]
case ${pipeline[0]} in
    0|61|62|63|64|65|66) phase=0; exit "${pipeline[0]}" ;;
    67) phase=0; exit 1 ;;
    *) exit 74 ;;
esac
