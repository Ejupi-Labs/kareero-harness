#!/usr/bin/env bash
# Assemble verified read-only comparison sources outside all three checkouts.
set -euo pipefail
umask 077
[[ $# == 1 && -d $1 && ! -L $1 && -O $1 ]]
target=$(realpath "$1")
[[ "$target" == "${RUNNER_TEMP:?}"/choice-controls.?????????? || "$target" == "$RUNNER_TEMP"/choice-package.??????????/driver ]]
[[ $(stat -c %a "$target") == 700 && -z $(ls -A -- "$target") ]]
driver="${GITHUB_WORKSPACE:?}/verifier/tests/installed-captured-choice"
reference="$GITHUB_WORKSPACE/helpers"
test "$(git -C "$reference" rev-parse HEAD)" = 'ebc6abb982c3e34eb7c17f156b3686e479df5f1a'
test "$(git -C "$reference" rev-parse 'HEAD^{tree}')" = '2fb58d9d3a032bd63a4011f6c8c5047104979784'
test "$(git -C "$GITHUB_WORKSPACE/verifier" rev-parse HEAD)" = "$GITHUB_SHA"
test -z "$(git -C "$reference" status --porcelain --ignored)"
test -z "$(git -C "$GITHUB_WORKSPACE/verifier" status --porcelain --ignored)"

copy_source() {
    [[ -f $1 && ! -L $1 && ! -e "$target/${1##*/}" ]]
    install -m 0400 -- "$1" "$target/"
}

for name in installed_webkit_bridge.py installed_form_reader.py installed_packet_question.py installed_first_fact.py installed_inbox_check.py installed_desktop_window.py installed_inbox_window.py installed_inbox_receipts.py linux_package_smoke.py linux_installed.py installed_capture_records.py installed_capture_window.py installed_packet_check.py installed_packet_records.py; do
    copy_source "$reference/tests/desktop-distribution/$name"
done
for name in choice_inputs.py choice_check.py choice_receiver.py choice_records.py choice_listing.py choice_headings.py choice_packet.py choice_owners.py choice_settings.py choice_stages.py run_choice.sh; do
    copy_source "$driver/$name"
done
if [[ "$target" == "$RUNNER_TEMP"/choice-controls.?????????? ]]; then
    for test in "$driver"/test_choice_*.py; do copy_source "$test"; done
fi
/usr/bin/python3 -IBS "$target/choice_inputs.py" >/dev/null
