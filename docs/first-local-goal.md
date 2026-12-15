# Your first local goal on Linux

This walkthrough builds the desktop and saves invented data. Use a disposable Linux desktop user with no existing Kareero data or pairing. A separate OS user also isolates the Firefox native-host registration if you later choose the paired browser trial. Do not copy personal data into it. The example uses no Kareero account, mail, AI service or paid product.

## Prepare and build

Start with a clean checkout. Record `git rev-parse HEAD`, `git status --short`, your Linux distribution and architecture (`uname -m`), tool versions and start time. The checks workflow pins Node.js **24.18.1** and Rust **1.96.0**. Install Tauri 2's Linux prerequisites, including WebKitGTK 4.1 development files, and D-Bus development files and `pkg-config`. On Debian/Ubuntu the D-Bus package is `libdbus-1-dev`; on Fedora it is `dbus-devel`. Install GNU binutils for packaging checks. See [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) and the [checks workflow](../.github/workflows/check.yml) for the full CI package list.

```sh
node --version
rustc --version
pkg-config --modversion dbus-1
npm ci
npm run tauri -- build --no-bundle -- --locked
sha256sum src-tauri/target/release/kareero
```

Install and dependency restore may download tools and packages. After the build, the goal and fact below can be used without connecting optional services. If `pkg-config` cannot find `dbus-1`, install the matching development package for your distribution and retry the check before building. For other build failures, identify the first failed prerequisite from the output and the Tauri guide; do not delete another profile to fix it. Record the build completion time and binary digest. A local build is not a release approval; see [release support](release-support.md).

## Save and reopen

The development build uses the same application identifier as the installed app, so a separate checkout alone does not isolate your data. In the disposable OS user, create a private directory and set all three XDG roots before launch. Keep the same terminal and values for reopening. The app's local data and configuration live under these roots; do not configure external integrations or credentials for this example.

```sh
trial_dir=$(mktemp -d "${TMPDIR:-/tmp}/kareero-local-goal.XXXXXXXX")
chmod 700 "$trial_dir"
mkdir -m 700 "$trial_dir/data" "$trial_dir/config" "$trial_dir/cache"
export XDG_DATA_HOME="$trial_dir/data" XDG_CONFIG_HOME="$trial_dir/config" XDG_CACHE_HOME="$trial_dir/cache"
src-tauri/target/release/kareero
```

1. On **Today**, choose **Create a goal**. Enter `Materials research in Winterthur` as **Goal title**, leave **Aim** blank and choose **Save goal**. Wait for the saved result.
2. Return to **Today**. Under **Profile and plans**, choose **Career profile**, then **Add a fact**. Select **Project**. In **What did you do?**, enter `I completed a synthetic materials analysis exercise.` In **Source reference**, enter `Practice exercise, self-reported.`
3. Choose **Review fact**, check the values and choose **Confirm and save**. The fact is saved in Career profile, separately from the goal. A draft disappears when the app closes; confirmation records your choice and does not verify its source.
4. Close the app normally. In the same terminal, run `src-tauri/target/release/kareero` again. On **Today**, open the saved goal and check its title. Return to **Career profile** and check the confirmed fact and source. If a save is uncertain, use the displayed check or recovery action before repeating it.

Use Tab, Shift+Tab and the displayed actions to try the path with a keyboard. Record the finish time, visible focus, result and any difficulty. For a separate, optional Firefox transfer, keep the disposable directory and the same XDG values so the paired desktop can reopen this goal. Start at the beginning of the [browser guide](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/main/docs/first-firefox-preview.md) for the independent preview, then follow its optional pairing steps and the [Linux installation and pairing instructions](../tools/distribution/linux-install.txt). Pairing is per OS user, not just per Firefox profile; never replace an existing pairing for this trial.

Keep all test roots until the chosen trial and its readback are verified. If you installed the desktop for pairing, its installer also creates launcher links in `~/.local/bin` in the disposable account; deleting only the XDG directory can leave stale links. Unpair the test registration first, close the browser, desktop and fixture sessions, and retire only the isolated test environment after checking its identity. Preserve any saved work you intend to keep and do not touch another profile or registration.
