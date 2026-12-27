#!/usr/bin/env bash
# Check a local receipt with the original desktop and the pinned observer.
set -euo pipefail
umask 077
python3 -EB tests/paired-today/local_observer.py admit
output=$(mktemp -d "${RUNNER_TEMP:?}/today-local.XXXXXXXXXX")
cleanup() {
    local status=$?
    trap - EXIT
    if [[ "${output%/*}" != "$RUNNER_TEMP" || ! "${output##*/}" =~ ^today-local\.[a-zA-Z0-9]{10}$ ]]; then
        exit 97
    fi
    if ! rm -rf --one-file-system -- "$output" || [[ -e "$output" || -L "$output" ]]; then
        echo 'comparison-cleanup-incomplete' >&2
        exit 97
    fi
    exit "$status"
}
trap cleanup EXIT
mkdir "$output/package"
python3 -EB tests/paired-today/local_observer.py build "$output"
archives=("$output/package/"*.tar.gz)
[[ ${#archives[@]} == 1 && -f "${archives[0]}" ]]
driver="$output/driver"
receipt="$output/package/package.json"
product_revision=68b67a1b28b5b8fd290140325d3bf48920d6f43e
product_tree=c9a5b61aca6f84efa80c7e3a01c5f7b5f0be98f5
proof=("$output" "$driver" "${archives[0]}" "$receipt")
python3 -EB tests/paired-today/local_observer.py stage "${proof[@]}"
status=0
bash "$driver/run_installed_inbox.sh" "${archives[0]}" "$receipt" \
    "$product_revision" "$product_tree" || status=$?
python3 -EB tests/paired-today/local_observer.py verify-stage "${proof[@]}"
exit "$status"
