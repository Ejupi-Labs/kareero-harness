#!/usr/bin/env bash
# Build the isolated fixture from the same verifier revision as its admission controls.
set -euo pipefail
umask 077
[[ $# == 1 && ${RUNNER_ENVIRONMENT:-} == github-hosted && ${GITHUB_EVENT_NAME:-} == workflow_dispatch ]]
[[ ${GITHUB_RUN_ATTEMPT:-} == 1 && ${GITHUB_SHA:-} == "$GITHUB_WORKFLOW_SHA" ]]
[[ "$GITHUB_REPOSITORY" == Ejupi-Labs/kareero-harness && "$GITHUB_REF" == refs/heads/reopen-a-saved-browser-attempt-in-the-installed-application ]]
output=$(realpath "$1")
[[ "$output" == "${RUNNER_TEMP:?}"/receipt-package.?????????? && -d "$output" && -O "$output" ]]
test "$(stat -c %a "$output")" = 700
repo="$GITHUB_WORKSPACE/verifier"
test "$(git -C "$repo" rev-parse HEAD)" = "$GITHUB_SHA"
test -z "$(git -C "$repo" status --porcelain --ignored)"
test "$(id -u)" != 0
test "$(uname -m)" = x86_64
mkdir -m 700 "$output/fixture" "$output/target"
git -C "$repo" checkout-index --all --prefix="$output/fixture/"
(
    cd "$repo"
    git ls-files -z | xargs -0 sha256sum -- >"$output/tracked-inputs"
)
cd "$output/fixture"
sha256sum --strict -c --quiet "$output/tracked-inputs"
export CARGO_TARGET_DIR="$output/target" CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
npm ci
npm run build
cargo metadata --manifest-path src-tauri/Cargo.toml --locked --no-deps --format-version 1 >"$output/native-metadata.json"
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib --no-run --message-format=json >"$output/native.json"
sha256sum --strict -c --quiet "$output/tracked-inputs"
/usr/bin/python3 -IBS "$repo/tests/installed-browser-receipt/receipt_seed.py" select \
    "$PWD" "$output/native.json" "$output/seed-producer" >"$output/seed.sha256"
test "$(wc -l <"$output/seed.sha256")" -eq 1
grep -Exq '[0-9a-f]{64}' "$output/seed.sha256"
fixture_root=$(sudo mktemp -d /run/kareero-tests.XXXXXXXX)
trap 'sudo rmdir -- "$fixture_root"' EXIT
sudo chown "$(id -u):$(id -g)" "$fixture_root"
export KAREERO_TEST_OWNER_DIRECTORY="$fixture_root"
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib campaign::verify::application_channel::tests:: \
    -- --test-threads=1 >"$output/controls.log"
grep -Eq '^test result: ok\. 3 passed; 0 failed; 1 ignored; 0 measured; [0-9]+ filtered out;' "$output/controls.log"
grep -Fxq 'test campaign::verify::application_channel::tests::receipt_seed_requires_the_disposable_home ... ok' "$output/controls.log"
test "$(sha256sum "$output/seed-producer" | cut -d' ' -f1)" = "$(cat "$output/seed.sha256")"
sha256sum --strict -c --quiet "$output/tracked-inputs"
echo "The three ordinary application channel controls passed. The isolated producer remains unrun."
