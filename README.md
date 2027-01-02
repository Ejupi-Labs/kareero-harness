# Kareero desktop

Kareero is a Tauri desktop app for managing a career search. Start on **Today**, save a career goal, then reopen it to review search inputs and listings. The app stores goals, confirmed profile facts and saved work in the current user's local application data.

[Installation and connections guide](docs/release-guide.md) · [Search and apply from a goal](docs/release-guide.md#search-and-apply-from-a-goal) · [Release support and verification](docs/release-support.md)

## What you can do

- Save a goal with a title and an optional aim. Add sourced project and employment facts in **Career profile**, then review and confirm each fact yourself.
- Save your name and contact details once in **Career profile**. Kareero then puts them on the CVs and cover letters which it prepares, at the top of a CV and at the end of a letter. Leave a field empty to keep it off. [What Kareero puts on a document](docs/release-guide.md#search-and-apply-from-a-goal)
- Reopen a goal and choose **Open agent session**. Review what the selected model will receive. Search vacancies saved to the goal, compare a vacancy with the goal using **Match**, **Gap** and **Unknown**, and prepare application materials from the evidence you reviewed.
- In **Settings → Connections**, configure a compatible local llama.cpp server, a GitHub Copilot connection through the GitHub CLI, or an OpenAI API project key on a supported platform. Kareero asks for a key or a Google client secret outside its pages: in a window of its own on Linux and Windows, and through a terminal helper on macOS. GitHub manages Copilot usage and charges. OpenAI bills API usage to the API project. [Connection setup and costs](docs/release-guide.md#connections)
- Review and authorize **Search with Panta** separately when you want a live Swiss search. It makes a network request. Saved vacancies can be reopened offline. You can also enter a listing manually and link it to a goal.
- Review the Gmail account, recipient, message and attachments for the selected vacancy. Choose **Approve this application** to grant permission for that attempt, then **Send approved application** to submit it. If **Submission unconfirmed** appears, use **Check this attempt**. The attempt may remain unconfirmed with send-only access. Checking makes no additional submission. [Gmail setup and delivery limits](docs/release-guide.md#gmail-authorization-and-delivery)
- With Linux browser pairing set up, review the supported synthetic Odoo listing and choose **Send to Kareero**. In the desktop app, open **Today → Saved work → Browser inbox**. Choose **Review later** to leave it pending, or **Choose a goal** and **Link to selected goal** to file it. [Browser evidence](#verified-browser-delivery)

## Verified browser delivery

Chrome 158 and Firefox 161 on Linux ARM64 each delivered the supported synthetic Odoo listing to Kareero. In each check, one send produced one listing. The Windows ARM64 desktop app showed one card for that delivery in **Browser inbox**. After quitting and reopening Kareero, the inbox still showed the same single card.

Safari verification covers only the unsigned Apple Silicon build of the containing app and Web Extension. [Browser companion and supported page](https://github.com/Ejupi-Labs/kareero-browser-extension#kareero-listing-preview)

## First local goal on Linux

Follow the [first local goal guide](docs/first-local-goal.md) to build from a clean checkout and save a synthetic goal and fact in a disposable profile. No account or model is needed for that local journey. [Contributing and reporting](CONTRIBUTING.md)

## Run from source

Use Node.js 24 and the Rust toolchain from the checks workflow (1.96.0). Install the Tauri 2 prerequisites for your platform, including WebView2 and the C++ build tools on Windows, Xcode tools on macOS, or WebKitGTK 4.1 development libraries on Linux. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) · [Project CI configuration](.github/workflows/check.yml)

```sh
npm ci
npm run tauri -- dev
```

On Linux, install the distribution D-Bus development files alongside the Tauri prerequisites. Use `libdbus-1-dev` and `pkg-config` on Debian or Ubuntu, or `dbus-devel` and `pkgconf-pkg-config` on Fedora. Check discovery with `pkg-config --modversion dbus-1`. Install GNU binutils for `readelf`. The Linux packager checks that the desktop shares the system D-Bus library with GTK and AT-SPI. If packaging fails on D-Bus, check the development package and the locked Cargo feature graph for a vendored copy, then rebuild from clean inputs.

For a release-mode desktop build, run `npm run tauri -- build --no-bundle -- --locked`. The repository also contains a CLI. Its `setup draft-goal` command reads a versioned JSON draft on standard input and stages it for review in the app.

## Platform and packaging

The Linux distribution includes the desktop, CLI and per-user listing inbox pairing tools. New Linux format-3 archives and their installed releases retain LICENSE, SOURCE.json and INSTALL.txt together; SOURCE.json records the exact source revision and build identity for contributor retrieval. The Windows ARM64 distribution includes an unsigned current-user installer, the desktop and the CLI used by the Chrome Companion native host. Open **Settings → Kareero Companion** to manage Windows pairing. The macOS packaging tools build an app bundle. Linux and macOS packages include a terminal helper for OpenAI API-key entry. Check the release notes for available downloads and verified platforms. [Linux installation and pairing](tools/distribution/linux-install.txt) · [Windows installation](tools/windows-installation.txt) · [Terminal connection setup](tools/distribution/terminal-connection.md) · [Releases](https://github.com/Ejupi-Labs/kareero-harness/releases)

The Apple Silicon package check opened the installed app and verified rollback. The installed helper created and removed
a synthetic Keychain entry. The independent key-value read timed out, so the app's own key read and request path remain
unverified by that check.

### Build an optional Linux ARM64 package

The ordinary Linux package leaves the local counter unavailable. To build the counter-enabled package on native Linux ARM64, use the normal Tauri prerequisites and GCC, G++, CMake 3.28 or later, Ninja, GNU binutils, Git, and tar. Supply a local llama.cpp Git repository containing revision `44d50873b56b568c28ef2ad8d6445069feaa9fbd`. The build verifies its tree and uses the committed source. It builds the CPU components without fetching dependencies or adding shared llama.cpp libraries.

```sh
python3 tools/distribution/package_unix.py --product . --output /path/to/output \
  --local-letter-counter-source /path/to/llama.cpp
```

The archive name ends in `-local-letter-counter.tar.gz`. The packager verifies that the captured desktop and CLI match the requested revision and variant, and the desktop verifies the compiled counter without opening a model or window. On the built desktop, `--check-local-letter-counter` returns `linked` for the optional package and `unavailable` for the ordinary package. The optional archive includes the upstream notices in `INSTALL.txt` and uses the existing installer format. Use a separate test installation for two packages built from the same commit, since the installer binds each retained revision to its first manifest.

Record the enabled desktop's runtime dependencies and test it on the target distribution before claiming support. A linked counter still needs a current verified applicant, worker and connection before the reviewed-letter flow can use it.

## Run the checks

```sh
npm run check
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --workspace --locked
cargo test --manifest-path src-tauri/crates/panta-source/Cargo.toml --locked --all-features
```

The [Checks workflow](.github/workflows/check.yml) can be started by hand for any branch, and its `part` choice runs `everything` (the default) or only `linux`, `windows`, `accounts`, `interface` or `others`, where a newer start of the same branch and part cancels the older one. Pull requests and pushes take no choice and select every job, subject to the conditions a job or step already had for that event and to [the rules for checks which cannot see a change](specs/run-checks-which-see-the-change/spec.md).

## License

Kareero Harness first-party code is licensed under the [GNU Affero General Public License, version 3 only](LICENSE) (`AGPL-3.0-only`).

Artwork is separate from the code license. The [interface artwork notice](src/assets/NOTICE.md) covers the mark and entrance artwork in that directory for the local interface; the desktop icon and other artifact-specific artwork require their own distribution review. The vendored [libsqlite3-sys manifest](src-tauri/vendor/libsqlite3-sys/Cargo.toml) and [license](src-tauri/vendor/libsqlite3-sys/LICENSE) retain upstream terms, as does SQLite under its existing terms. First-party Kareero additions in `src-tauri/vendor/libsqlite3-sys/sqlite3/kareero_*` and their integration code are covered by the Kareero code license. The optional local letter counter has separate [third-party notices](src-tauri/native/local-letter-counter/NOTICE.txt). The font files in `src-tauri/crates/pdf-document/fonts` are under the [SIL Open Font License 1.1](src-tauri/crates/pdf-document/fonts/OFL.txt), with their copyright lines. Other dependencies and native build inputs retain their own terms and notices. Review the exact source, bundled components, attribution and distribution rights for each artifact before distribution.
