#!/bin/bash
# Keep the standard package for comparison. Only its workspace twin enters the new account.
set -euo pipefail
umask 077
[[ $# == 4 && $GITHUB_EVENT_NAME == workflow_dispatch && $GITHUB_RUN_ATTEMPT == 1 ]]
[[ $GITHUB_REPOSITORY == Ejupi-Labs/kareero-harness && $GITHUB_REF == refs/heads/check-my-saved-documents-in-the-installed-application ]]
[[ $GITHUB_WORKFLOW_REF == "$GITHUB_REPOSITORY/.github/workflows/linux-desktop.yml@$GITHUB_REF" ]]
[[ $GITHUB_WORKFLOW_SHA == "$GITHUB_SHA" && $GITHUB_SHA =~ ^[a-f0-9]{40}$ ]]
[[ $RUNNER_ENVIRONMENT == github-hosted && $RUNNER_OS == Linux && $RUNNER_ARCH == X64 ]]
[[ $(id -u) != 0 && $(uname -m) == x86_64 && $RUSTUP_TOOLCHAIN == 1.96.0 ]]
grep -Fxq 'VERSION_ID="26.04"' /etc/os-release
grep -Fxq 'ID=ubuntu' /etc/os-release
ordinary=$1 standard=$2 revision=$3 tree=$4
[[ $revision == c2b54c9896f0c54acd1b73a31bb1d56d8251614b && $tree == da41d20e7e05a46dc55e1141277802600283e4c5 ]]
[[ $revision == "$EXPECTED_REVISION" && $tree == "$EXPECTED_TREE" && $revision != "$GITHUB_SHA" ]]
product=$GITHUB_WORKSPACE/product
verifier=$GITHUB_WORKSPACE/verifier
driver=$verifier/tests/desktop-distribution
visit=$driver/installed_original_files_visit.py
[[ $(pwd -P) == "$product" && $PWD == "$product" && $0 == "$driver/run_installed_original_files.sh" ]]
[[ $(realpath "$0") == "$0" && $(git log -1 --format='%H %T') == "$revision $tree" ]]
[[ $(git -C "$verifier" rev-parse HEAD) == "$GITHUB_SHA" ]]
git -C "$verifier" merge-base --is-ancestor "$revision" HEAD
[[ -z $(git status --porcelain --untracked-files=all) && -z $(git -C "$verifier" status --porcelain --untracked-files=all --ignored) ]]
for path in "$ordinary" "$standard"; do
    [[ -f $path && ! -L $path && -O $path && $(realpath "$path") == "$path" && $path == "$RUNNER_TEMP"/* ]]
done
[[ $standard == "${ordinary%/*}/package.json" && $ordinary == *.tar.gz ]]
workspace=$(mktemp -d "$RUNNER_TEMP/kareero-originals.XXXXXXXXXX")
trap 'rm -rf -- "$workspace"' EXIT
sha() { sha256sum -- "$1" | cut -d' ' -f1; }
standard_digest=$(sha "$standard")
ordinary_digest=$(sha "$ordinary")

# Run the product controls against their own checkout and the split controls against the verifier.
for pattern in 'test_*cv_workspace*.py' 'test_installed_workspace*.py' 'test_installed_desktop_resources.py' \
               'test_installed_campaign_cv*.py' 'test_installed_word*.py'; do
    python3 -B -m unittest discover -s tests/desktop-distribution -p "$pattern" >>"$workspace/controls" 2>&1
done
python3 -B -m unittest discover -s "$driver" -p 'test_installed_original_files*.py' >>"$workspace/controls" 2>&1
output=$workspace/archive
mkdir "$output"
python3 -B tools/distribution/package_unix.py --product "$product" --output "$output" --cv-inspection-workspace \
    >"$workspace/optional-build" 2>&1
archives=("$output"/*.tar.gz)
[[ ${#archives[@]} == 1 && -f ${archives[0]} && ! -L ${archives[0]} ]]
archive=${archives[0]}
name=${archive##*/}
[[ $name =~ ^Kareero-[A-Za-z0-9.+-]+-linux-x86_64-[a-f0-9]{12}-cv-inspection-workspace\.tar\.gz$ ]]
receipt=$workspace/package.json

# Use the actual split dispatch for provenance. The stock single-checkout CLI requires
# identical workflow and product revisions, so call its archive checks independently.
python3 -B - "$driver" "$revision" "$tree" "$standard" "$ordinary" "$archive" >"$receipt" 2>"$workspace/comparison" <<'PY'
import json, os, sys, tempfile
from pathlib import Path
driver, revision, tree, standard, ordinary, archive = sys.argv[1:]
product = Path.cwd()
sys.path.insert(0, driver)
import linux_package_smoke as smoke
sys.path.insert(0, str(product / 'tests/desktop-distribution'))
import cv_workspace_archive as twin
from installed_cv_workspace import check_receipt

event, workflow, actual, blobs = smoke.provenance(product, revision)
smoke.check(event == 'workflow_dispatch' and workflow == os.environ['GITHUB_SHA'] != revision and actual == tree,
            'Wrong split source.')
optional = twin.inspection_inputs(product, revision, blobs)
ordinary, archive = Path(ordinary), Path(archive)
smoke.check(all(not item.is_relative_to(product) for item in (ordinary, archive)) and archive != ordinary,
            'Wrong package location.')
before, after = twin.archive_identity(ordinary), twin.archive_identity(archive)
path = Path(standard)
smoke.check(0 < path.stat().st_size <= 65536, 'Wrong standard receipt size.')
data = smoke.read_json(path.read_bytes())
smoke.check((data['schema'], data['outcome'], data['phase'], data['variant'], data['platform'],
             data['sourceRevision'], data['tree'], data['workflowRevision'], data['event'], data['archive']) ==
            ('current-linux-package-v1', 'PASS', 'complete', 'default', 'linux-x86_64',
             revision, tree, workflow, event, before), 'Wrong standard receipt.')
smoke.check_record(data['negativeControls'], {name: 'PASS' for name in smoke.CONTROL_NAMES})
smoke.check_record(data['controlRun'], {key: 5 if key == 'testsRun' else 0 for key in smoke.CONTROL_COUNTS})
with tempfile.TemporaryDirectory(prefix='kareero-cv-archive-') as tmp:
    root = Path(tmp)
    normal, version = smoke.checked_archive(ordinary, root / 'ordinary', revision, tree, blobs)
    raw, other = twin.checked_inspection_archive(archive, root / 'inspection', revision, tree, optional)
    basename = f'Kareero-{version}-linux-x86_64-{revision[:12]}'
    smoke.check(data['version'] == version == other and ordinary.name == basename + '.tar.gz'
                and archive.name == basename + '-' + twin.VARIANT + '.tar.gz', 'Wrong variants.')
    smoke.check_record(data['members'], {
        name: {**smoke.identity(value), 'archiveMode': '0755' if name in smoke.EXECUTABLES else '0644',
               'installedMode': '0700' if name in smoke.EXECUTABLES else '0600'}
        for name, value in normal.items()})
    twin.verify_dependencies(product, root / 'ordinary', normal)
    twin.verify_dependencies(product, root / 'inspection', raw)
    cross = twin.cross_refusals(ordinary, archive, root, revision, tree, blobs, optional)
smoke.check((twin.archive_identity(ordinary), twin.archive_identity(archive)) == (before, after)
            and smoke.source_identity(product, revision) == (tree, blobs)
            and twin.inspection_inputs(product, revision, blobs) == optional, 'Changed package inputs.')
result = dict(schema=twin.SCHEMA, outcome='PASS', sourceRevision=revision, tree=tree, variant=twin.VARIANT,
              archive=after, ordinary=before, members={key: smoke.identity(value) for key, value in raw.items()},
              crossChecks=cross)
check_receipt(result, revision, tree, after)
print(json.dumps(result, sort_keys=True))
PY
digest=$(sha "$archive")
receipt_digest=$(sha "$receipt")

# Select exactly the native library-test ELF. Run its four inert controls only.
export CARGO_TARGET_DIR="$workspace/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir "$CARGO_TARGET_DIR"
manifest=$product/src-tauri/Cargo.toml
cargo metadata --manifest-path "$manifest" --locked --no-deps --format-version 1 >"$workspace/metadata" 2>"$workspace/compiler"
cargo test --manifest-path "$manifest" --locked --package kareero --lib --no-run \
    --message-format=json >"$workspace/build" 2>>"$workspace/compiler"
select_native() {
    python3 -B tests/linux-saved-cv/select_artifact.py "$workspace/metadata" "$workspace/build" "$manifest" "$CARGO_TARGET_DIR"
}
select_native >"$workspace/selected"
mapfile -t selection <"$workspace/selected"
[[ ${#selection[@]} == 2 && ${selection[1]} =~ ^[a-f0-9]{64}$ ]]
native=${selection[0]}
native_digest=${selection[1]}
[[ $native == "$CARGO_TARGET_DIR/debug/deps/"* && $(sha "$native") == "$native_digest" ]]
"$native" 'campaign::installed_source_input::tests::' --test-threads=1 --format pretty >"$workspace/fixture" 2>&1
grep -Eq '^test result: ok\. 4 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out;' "$workspace/fixture"
for test_name in source_fixture_only_supplies_existing_goal_eligibility \
                 source_fixture_refuses_another_goal_or_incomplete_preserved_baseline \
                 source_fixture_refuses_existing_source_or_unsettled_catalogue \
                 installed_source_input_staging_has_a_fixed_name_boundary; do
    grep -Fxq "test campaign::installed_source_input::tests::$test_name ... ok" "$workspace/fixture"
done

bind_sources() {
    python3 -B "$visit" bindings "$product" "$verifier" "$GITHUB_SHA" "$archive" "$ordinary" "$receipt" "$native"
}
binding=$(bind_sources)
read -r -a pins <<<"$binding"
[[ ${#pins[@]} == 13 && ${pins[*]} == "$binding" && ${pins[0]} == "$revision" && ${pins[1]} == "$tree" ]]
[[ ${pins[2]} == "$digest" && ${pins[3]} == "$ordinary_digest" && ${pins[10]} == "$native_digest" ]]
[[ ${pins[11]} == "$GITHUB_SHA" && ${pins[12]} == "$(git -C "$verifier" rev-parse 'HEAD^{tree}')" ]]
verify_sources() {
    [[ $(sha "$standard") == "$standard_digest" && $(sha "$ordinary") == "$ordinary_digest" ]]
    [[ $(sha "$receipt") == "$receipt_digest" && $(sha "$archive") == "$digest" ]]
    select_native | cmp -s - "$workspace/selected"
    [[ $(bind_sources) == "$binding" ]]
}
verify_sources

sources=()
for source in installed_cv_workspace cv_workspace_archive linux_package_smoke linux_installed \
              installed_workspace_visit installed_desktop_resources installed_workspace_records \
              installed_workspace_window installed_webkit_bridge installed_campaign_cv_records \
              installed_campaign_cv_window installed_campaign_cv_visit installed_word_folder \
              installed_word_copy_records installed_word_copy_window installed_word_copy_visit; do
    sources+=("tests/desktop-distribution/$source.py")
done
for source in ordinary_publication ordinary_publication_records case_results native_scope observe published_save_records; do
    sources+=("tests/linux-saved-cv/$source.py")
done
for source in records window check visit; do
    sources+=("$driver/installed_original_files_$source.py")
done
[[ ${#sources[@]} == 26 ]]

verify_account() (
    set -euo pipefail
    account=kareero-cv-check stage= unit= created=no uid= service=no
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
        printf 'original-files %s\n' "$status" >"$record" || exit 97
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
    printf '%s\n' "$uid" >"$workspace/source-input-account"
    group=$(id -g "$account")
    [[ $group =~ ^[1-9][0-9]*$ ]]
    sources+=("$archive" "$receipt" "$workspace/source-input-account")
    for source in "${sources[@]}"; do
        sudo -n install -o root -m 0440 -g "$account" "$source" "$stage/${source##*/}"
    done
    sudo -n install -o root -m 0550 -g "$account" "$native" "$stage/source-input-native"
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
        for source in "${sources[@]}"; do
            staged_file "$source" "$stage/${source##*/}" 440
        done
        staged_file "$native" "$stage/source-input-native" 550
        [[ $(sha "$native") == "$native_digest" ]]
    }
    verify_stage
    verify_sources
    service=yes
    code=0
    sudo -n systemd-run --quiet --wait --pipe --collect --unit="$unit" --uid="$account" --gid="$account" \
        --working-directory="$stage/home" --property=RuntimeMaxSec=920s --property=TimeoutStopSec=15s \
        --property=KillMode=control-group --property=MemoryMax=4G --property=MemorySwapMax=0 --property=TasksMax=256 \
        --property=UMask=0077 --property=PrivateNetwork=yes --property=PrivateTmp=yes --property=NoNewPrivileges=yes \
        --property=ProtectSystem=strict --property=ProtectHome=yes --property=ReadWritePaths="$stage/home" \
        /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$stage/home" PYTHONDONTWRITEBYTECODE=1 \
        XDG_CONFIG_HOME="$stage/home/config" XDG_DATA_HOME="$stage/home/.local/share" \
        XDG_CACHE_HOME="$stage/home/cache" XDG_STATE_HOME="$stage/home/state" XDG_RUNTIME_DIR="$stage/home/runtime" \
        /usr/bin/python3 -EsB "$stage/installed_original_files_visit.py" run "$stage/$name" "$stage/package.json" \
        "${pins[@]}" </dev/null >"$workspace/result.json" || code=$?
    verify_stage
    exit "$code"
)

# The guest receipt is never sufficient. Only host cleanup can write this retirement proof.
set +e
verify_account >"$workspace/carrier" 2>&1
code=$?
set -e
if [[ ! -f $workspace/retired || -L $workspace/retired || ! -O $workspace/retired ]] ||
   ! printf 'original-files %s\n' "$code" | cmp -s - "$workspace/retired"; then
    code=97
fi
verify_sources
summary=0
python3 -B "$visit" summarize "$workspace/result.json" "$code" "${pins[@]}" || summary=$?
if [[ $code != 0 ]]; then exit "$code"; fi
exit "$summary"
