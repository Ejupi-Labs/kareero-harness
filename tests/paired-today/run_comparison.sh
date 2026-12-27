#!/usr/bin/env bash
# Keep the original desktop, extension and observer in separate clean checkouts.
set -euo pipefail
umask 077
python3 -EB tests/paired-today/paired_observer.py admit
output=$(mktemp -d "${RUNNER_TEMP:?}/today-pair.XXXXXXXXXX")
cleanup() {
    local status=$?
    trap - EXIT
    if [[ "${output%/*}" != "$RUNNER_TEMP" || ! "${output##*/}" =~ ^today-pair\.[a-zA-Z0-9]{10}$ ]]; then
        exit 97
    fi
    if ! rm -rf --one-file-system -- "$output" || [[ -e "$output" || -L "$output" ]]; then
        echo 'comparison-cleanup-incomplete' >&2
        exit 97
    fi
    exit "$status"
}
trap cleanup EXIT
mkdir "$output/package" "$output/anonymous-home"
extension_revision=3a90005fd529d98b50c2393578e433a98d48f3c0
extension_tree=d88dfec97349ec5abab6c08f9e3d3d49d032888c
anonymous_git() {
    env -i HOME="$output/anonymous-home" PATH=/usr/bin:/bin LANG=C.UTF-8 \
        GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_TERMINAL_PROMPT=0 GIT_ASKPASS=/bin/false \
        GIT_NO_REPLACE_OBJECTS=1 GIT_NO_LAZY_FETCH=1 \
        /usr/bin/git --no-replace-objects -c credential.helper= -c http.extraHeader= -c http.followRedirects=false "$@"
}
{
    anonymous_git init --quiet "$output/addon" &&
    anonymous_git -C "$output/addon" fetch --quiet --depth=1 --no-tags \
        https://github.com/Ejupi-Labs/kareero-browser-extension.git "$extension_revision" &&
    anonymous_git -C "$output/addon" checkout --quiet --detach "$extension_revision" &&
    test "$(anonymous_git -C "$output/addon" rev-parse HEAD)" = "$extension_revision" &&
    test "$(anonymous_git -C "$output/addon" rev-parse 'HEAD^{tree}')" = "$extension_tree" &&
    extension_status=$(anonymous_git -C "$output/addon" status --porcelain --untracked-files=all) &&
    test -z "$extension_status"
} >"$output/extension-checkout.log" 2>&1 || { echo 'firefox-extension-source-unavailable' >&2; exit 1; }

powershell=$(realpath -e "$(command -v pwsh)" 2>/dev/null) || {
    echo 'firefox-extension-package-unavailable' >&2; exit 1;
}
env -i HOME="$output/anonymous-home" PATH=/usr/bin:/bin LANG=C.UTF-8 POWERSHELL_TELEMETRY_OPTOUT=1 \
    "$powershell" -NonInteractive -NoProfile -File "$output/addon/tools/package.ps1" \
    -OutputDirectory "$output/paired" -FirefoxDelivery >"$output/extension-package.log" 2>&1 || {
        echo 'firefox-extension-package-unavailable' >&2; exit 1;
    }

python3 -IB tests/paired-today/comparison_package.py --product "$GITHUB_WORKSPACE/product" --output "$output/package"
archives=("$output/package/"*.tar.gz)
[[ ${#archives[@]} == 1 && -f "${archives[0]}" ]]
driver="$output/driver"
receipt="$output/package/package.json"
product_revision=68b67a1b28b5b8fd290140325d3bf48920d6f43e
product_tree=c9a5b61aca6f84efa80c7e3a01c5f7b5f0be98f5
proof=("$output" "$driver" "${archives[0]}" "$receipt")
python3 -EB tests/paired-today/paired_observer.py stage "${proof[@]}"
status=0
bash "$driver/run_installed_inbox.sh" "${archives[0]}" "$receipt" \
    "$product_revision" "$product_tree" firefox "$output" || status=$?
python3 -EB tests/paired-today/paired_observer.py verify-stage "${proof[@]}"
exit "$status"
