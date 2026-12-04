# Run the seeded desktop preflight

Use the intended Ubuntu ARM64 runner with the [desktop workflow dependencies](../../.github/workflows/linux-guided-model.yml). Prepare a clean checkout at the application pin and keep the verifier and build inputs in separate paths. Use the same host and package for the preflight and any separately approved real-model case.

## Stage the inputs

Set `verifier` to the absolute path of this verifier checkout, `candidate` to the clean `6d5ab9f82c295ea286f0691b6e0643a9821450a4` checkout, and `staging` to a new private build directory. Build the ordinary archive before making the temporary seed entry point. The build directory and all generated files stay outside both checkouts.

```bash
set -euo pipefail
test "$(git -C "$candidate" rev-parse HEAD)" = 6d5ab9f82c295ea286f0691b6e0643a9821450a4
test "$(git -C "$candidate" rev-parse 'HEAD^{tree}')" = 7db0d8b32de56055cad2be3d64076e479e0d7b29
test -z "$(git -C "$candidate" status --porcelain --untracked-files=all)"
export RUSTUP_TOOLCHAIN=1.96.0 CARGO_TARGET_DIR="$staging/target"
python3 -B "$candidate/tools/distribution/package_unix.py" \
  --product "$candidate" --output "$staging/distribution"
git clone --shared --no-checkout -- "$candidate" "$staging/seed-source"
git -C "$staging/seed-source" checkout --detach 6d5ab9f82c295ea286f0691b6e0643a9821450a4
test "$(git -C "$staging/seed-source" rev-parse 'HEAD^{tree}')" = 7db0d8b32de56055cad2be3d64076e479e0d7b29
python3 -B "$verifier/tests/linux-native-model/stage.py" "$staging/seed-source"
(
  cd "$staging/seed-source"
  npm ci --no-audit --no-fund
  npm run build
  cargo build --manifest-path src-tauri/Cargo.toml --release --locked \
    --bin kareero-native-guided-qualification
)
```

Identify the sole Linux ARM64 archive under `staging/distribution`. Record its SHA-256 and the seeder SHA-256 as `archive_sha` and `seed_sha`. Use the separate seeder at `staging/target/release/kareero-native-guided-qualification` only for profile preparation.

## Observe one synthetic request

Run the unit controls and preflight with the ordinary runner user. The preflight creates and removes its temporary home and launches the installed program normally. Its only provider transport is the owned synthetic loopback listener.

```bash
python3 -B -m unittest discover -s "$verifier/tests/linux-guided-model" -p '*_test.py'
bash "$verifier/tests/linux-guided-model/seeded-preflight.sh" \
  "$candidate" "$archive" "$archive_sha" \
  "$staging/target/release/kareero-native-guided-qualification" "$seed_sha"
```

Require `PASS`, one POST, normal app closure, closed listeners and zero scope exit. A failure at `SAVED_GOAL_VISIBLE`, `SAVED_GOAL_OPEN`, `GOAL_DETAIL_VISIBLE` or `AGENT_OPEN` distinguishes the navigation boundary. Later stages identify review, transport, rendering or cleanup. Keep the receipt on the test owner’s storage.

## Combined hosted qualification

After the exact native Qwen3 4B job passes its reply oracle and the desktop carrier is reviewed, select only the first attempt at `verify/linux-arm64-qwen-seeded-desktop`. The job binds the positive native receipt to its exact run and attempt, then builds the ordinary app and the seeder. The synthetic preflight runs first on that same machine and must pass with the exact installed ELF. Its model response is synthetic.

The real turn starts in a new equally seeded profile after the synthetic scope settles. It rechecks the ELF and memory with the ordinary app open. It uses the unchanged model, one Ask, matching result and reply digests and a cold reopen after shutting down the worker. A failed gate leaves the real phase unstarted. Only the real arm can supply the desktop model qualification receipt.
