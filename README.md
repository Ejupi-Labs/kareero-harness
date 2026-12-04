# Kareero desktop

Kareero is a Tauri desktop app for managing a career search. Start on **Today**, save a career goal, then reopen it to review search inputs and listings. The app stores goals, confirmed profile facts and saved work in the current user's local application data.

[Installation and connections guide](docs/release-guide.md) · [Release support and verification](docs/release-support.md)

## What you can do

- Save a goal with a title and an optional aim. Confirm project and employment facts separately in your profile.
- Review the inputs for a saved-goal search and reopen its results. **Search with Panta** makes a network request. Saved vacancies can be reopened offline. You can also enter a listing manually and link it to a goal.
- If you already run a compatible single-model llama.cpp server on this computer, connect it to review role suggestions drawn from the goal text.
- Compare a vacancy with a goal using **Match**, **Gap** and **Unknown**. Prepare application materials and keep a local follow-up record.
- With the Linux browser receiver configured, use **Send to Kareero** in the paired browser companion after reviewing the listing. In the desktop app, open **Today** → **Saved work** → **Browser inbox**. Choose **Review later** to leave the listing pending, or **Choose a goal** and **Link to selected goal** to file it.

## Verified browser delivery

Chrome 158 and Firefox 161 on Linux ARM64 each delivered the supported synthetic Odoo listing to Kareero. In each check, one send produced one listing. The Windows ARM64 desktop app showed one card for that delivery in **Browser inbox**. After quitting and reopening Kareero, the inbox still showed the same single card.

Safari verification covers only the unsigned Apple Silicon build of the containing app and Web Extension. [Browser companion and supported page](https://github.com/Ejupi-Labs/kareero-browser-extension#kareero-listing-preview)

## Run from source

Use Node.js 24 and the Rust toolchain from the checks workflow (1.96.0). Install the Tauri 2 prerequisites for your platform, including WebView2 and the C++ build tools on Windows, Xcode tools on macOS, or WebKitGTK 4.1 development libraries on Linux. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) · [Project CI configuration](.github/workflows/check.yml)

```sh
npm ci
npm run tauri -- dev
```

For a release-mode desktop build, run `npm run tauri -- build --no-bundle -- --locked`. The repository also contains a CLI. Its `setup draft-goal` command reads a versioned JSON draft on standard input and stages it for review in the app.

## Platform and packaging

The Linux distribution includes the desktop, CLI and per-user browser pairing tools. The Windows ARM64 distribution includes an unsigned current-user installer, the desktop and CLI. Browser pairing is implemented for Linux. The macOS packaging tools build an app bundle. Linux and macOS packages include a terminal helper for OpenAI API-key entry. These are source and packaging capabilities. Check the repository's Releases page for published downloads. [Linux installation and pairing](tools/distribution/linux-install.txt) · [Windows installation](tools/windows-installation.txt) · [Terminal connection setup](tools/distribution/terminal-connection.md) · [Releases](https://github.com/Ejupi-Labs/kareero-harness/releases)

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
