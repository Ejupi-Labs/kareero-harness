# Get started with Kareero

Use a release archive for your operating system and CPU when one is available. You can also build from source with the Node.js, Rust and Tauri prerequisites in the README. [Releases](https://github.com/Ejupi-Labs/kareero-harness/releases) · [Run from source](../README.md#run-from-source)

## Install and recover

| Platform | Start here |
| --- | --- |
| Linux | Use the archive for your architecture and the system WebKitGTK 4.1 and GTK3 libraries. Verify the archive checksum, extract it, then run `./linux_install.py install` as the user who will use Kareero. Start Kareero from the desktop application menu. [Linux installation and recovery](../tools/distribution/linux-install.txt) |
| Windows ARM64 | Install Microsoft Edge WebView2 Runtime, extract the complete ZIP and run the unsigned **Kareero Setup.exe** for your user. Open the installed **Kareero.exe**. [Windows installation and recovery](../tools/windows-installation.txt) |
| macOS Apple Silicon | Use the app bundle when provided for that release, or build it with the macOS and Tauri prerequisites. Check the release notes for the signing and distribution terms of that bundle. [Platform and packaging](../README.md#platform-and-packaging) |

Close the app before upgrading or rolling back. The program and its user data have separate lifecycles. The previous program still needs a compatible data schema to open the retained data. [Linux installation and recovery](../tools/distribution/linux-install.txt) · [Windows installation and recovery](../tools/windows-installation.txt)

## Work from a saved goal

1. Open **Today → Create a goal**. Save a title and an optional aim. Reopen the goal to work on its saved searches and listings.
2. Select a saved listing before assessing or drafting materials. For a live Swiss search, review the goal, source and search inputs before you authorize the request.
3. For local role suggestions, use a compatible single-model llama.cpp server listening on `127.0.0.1`. Choose it from **Suggest role terms** for the goal, then review what will be sent to the model. Manual entry remains available.

## Connections in candidate builds

When the build offers **Open agent session**, start from the saved goal. Review the selected model, destination and included goal data before choosing **Ask the agent**. If an external search is needed, review and authorize it separately, save the result to the original goal, then choose **Use in agent session** where available. Opening **Settings → Connections** reads the local configuration. A configured connection needs a successful request to establish that it is reachable. See the [verification matrix](release-support.md) for what has been exercised.

When a build offers Gmail authorization, enable the Gmail API in a Google Cloud project, configure the OAuth consent screen and audience, create a **Desktop app** OAuth client and add permitted test users if the app is in External testing. Use the build's native protected prompt for any requested client credential. [Gmail desktop client prerequisites](https://developers.google.com/workspace/gmail/api/quickstart/python) · [Desktop OAuth flow](https://developers.google.com/identity/protocols/oauth2/native-app)

Kareero requests identity and `gmail.send`. Review the account, recipient, message and attachments before authorizing a send. Gmail API acceptance and delivery to the recipient are separate outcomes. After an uncertain attempt, a send-only grant cannot inspect Sent mail to confirm it. [Gmail scopes](https://developers.google.com/workspace/gmail/api/auth/scopes)
