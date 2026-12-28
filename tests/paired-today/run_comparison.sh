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
extension_revision=3ccdd54e631a89442c4601f999b59ea28ff693dc
extension_tree=6ab963d9530c9f3ca3464a1cf261f7f8958109c4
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
product_revision=9ad59a9a8096bb68375f125e82878dae915fe491
product_tree=d0bb0b4aaec9c61c6e50145b980a37d948da3a80
proof=("$output" "$driver" "${archives[0]}" "$receipt")
python3 -EB tests/paired-today/paired_observer.py stage "${proof[@]}"
for visit in review driver; do
    status=0
    bash "$output/$visit/run_installed_inbox.sh" "${archives[0]}" "$receipt" \
        "$product_revision" "$product_tree" firefox "$output" || status=$?
    python3 -EB tests/paired-today/paired_observer.py verify-stage "${proof[@]}"
    if [[ $status != 0 ]]; then exit "$status"; fi
done
