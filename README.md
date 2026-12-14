# Kareero desktop

Kareero is a Tauri desktop app for managing a career search. Start on **Today**, save a career goal, then reopen it to review search inputs and listings. The app stores goals, confirmed profile facts and saved work in the current user's local application data.

[Installation and connections guide](docs/release-guide.md) · [Search and apply from a goal](docs/release-guide.md#search-and-apply-from-a-goal) · [Release support and verification](docs/release-support.md)

## What you can do

- Save a goal with a title and an optional aim. Add sourced project and employment facts in **Career profile**, then review and confirm each fact yourself.
- Reopen a goal and choose **Open agent session**. Review what the selected model will receive. Search vacancies saved to the goal, compare a vacancy with the goal using **Match**, **Gap** and **Unknown**, and prepare application materials from the evidence you reviewed.
- In **Settings → Connections**, configure a compatible local llama.cpp server, a GitHub Copilot connection through the GitHub CLI, or an OpenAI API project key on a supported platform. GitHub manages Copilot usage and charges. OpenAI bills API usage to the API project. [Connection setup and costs](docs/release-guide.md#connections)
- Review and authorize **Search with Panta** separately when you want a live Swiss search. It makes a network request. Saved vacancies can be reopened offline. You can also enter a listing manually and link it to a goal.
- Review the Gmail account, recipient, message and attachments for the selected vacancy. Choose **Approve this application** to grant permission for that attempt, then **Send approved application** to submit it. If **Submission unconfirmed** appears, use **Check this attempt**. The attempt may remain unconfirmed with send-only access. Checking makes no additional submission. [Gmail setup and delivery limits](docs/release-guide.md#gmail-authorization-and-delivery)
- With Linux browser pairing set up, review the supported synthetic Odoo listing and choose **Send to Kareero**. In the desktop app, open **Today → Saved work → Browser inbox**. Choose **Review later** to leave it pending, or **Choose a goal** and **Link to selected goal** to file it. [Browser evidence](#verified-browser-delivery)

## Verified browser delivery

Chrome 158 and Firefox 161 on Linux ARM64 each delivered the supported synthetic Odoo listing to Kareero. In each check, one send produced one listing. The Windows ARM64 desktop app showed one card for that delivery in **Browser inbox**. After quitting and reopening Kareero, the inbox still showed the same single card.

Safari verification covers only the unsigned Apple Silicon build of the containing app and Web Extension. [Browser companion and supported page](https://github.com/Ejupi-Labs/kareero-browser-extension#kareero-listing-preview)

## Run from source

Use Node.js 24 and the Rust toolchain from the checks workflow (1.96.0). Install the Tauri 2 prerequisites for your platform, including WebView2 and the C++ build tools on Windows, Xcode tools on macOS, or WebKitGTK 4.1 development libraries on Linux. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) · [Project CI configuration](.github/workflows/check.yml)

```sh
npm ci
npm run tauri -- dev
```

On Linux, install the distribution D-Bus development files alongside the Tauri prerequisites. Use `libdbus-1-dev` and `pkg-config` on Debian or Ubuntu, or `dbus-devel` and `pkgconf-pkg-config` on Fedora. Check discovery with `pkg-config --modversion dbus-1`. Install GNU binutils for `readelf`. The Linux packager checks that the desktop shares the system D-Bus library with GTK and AT-SPI. If packaging fails on D-Bus, check the development package and the locked Cargo feature graph for a vendored copy, then rebuild from clean inputs.

For a release-mode desktop build, run `npm run tauri -- build --no-bundle -- --locked`. The repository also contains a CLI. Its `setup draft-goal` command reads a versioned JSON draft on standard input and stages it for review in the app.

## Platform and packaging

The Linux distribution includes the desktop, CLI and per-user listing inbox pairing tools. The Windows ARM64 distribution includes an unsigned current-user installer, the desktop and the CLI used by the Chrome Companion native host. Open **Settings → Kareero Companion** to manage Windows pairing. The macOS packaging tools build an app bundle. Linux and macOS packages include a terminal helper for OpenAI API-key entry. Check the release notes for available downloads and verified platforms. [Linux installation and pairing](tools/distribution/linux-install.txt) · [Windows installation](tools/windows-installation.txt) · [Terminal connection setup](tools/distribution/terminal-connection.md) · [Releases](https://github.com/Ejupi-Labs/kareero-harness/releases)

The Apple Silicon package check opened the installed app and verified rollback. The installed helper created and removed
a synthetic Keychain entry. The independent key-value read timed out, so the app's own key read and request path remain
unverified by that check.

## Run the checks

```sh
npm run check
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --workspace --locked
cargo test --manifest-path src-tauri/crates/panta-source/Cargo.toml --locked --all-features
```
