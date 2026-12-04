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

Open **Settings → Connections** in a build that offers setup. Opening the page reads the saved inventory. A successful request establishes whether a configured connection is reachable. The [verification matrix](release-support.md) lists the measured paths.

| Connection | Set it up and understand the cost |
| --- | --- |
| Local model | Start a compatible single-model llama.cpp server on `127.0.0.1`. Under **Local AI model**, choose **Set up**, enter its port and choose **Find available models**. Select the reported model and choose **Continue**. This route runs on your device without provider inference charges. |
| GitHub Copilot | On Windows ARM64, Linux ARM64 or Linux x86-64, install the official native Copilot CLI 1.0.120 and the official GitHub CLI (`gh`); make both available on the PATH inherited by Kareero. As the same user, sign in with `gh auth login --hostname github.com` using eligible GitHub access and the system credential store. Under **AI provider account**, choose **Set up** and **Find available models**, select an eligible model and choose **Continue**. GitHub manages the plan, allowance and any charges. [Copilot CLI 1.0.120](https://github.com/github/copilot-cli/releases/tag/v1.0.120) · [GitHub CLI sign-in](https://cli.github.com/manual/gh_auth_login) · [GitHub billing](https://docs.github.com/en/copilot/concepts/billing-and-usage/individuals/billing) |
| OpenAI API | On Windows, create a key for your OpenAI API project. Under **AI API key**, choose **Set up**, enter a model identifier and choose **Continue**. Use only the native protected prompt for the key. OpenAI bills API usage to the API project. [OpenAI API pricing](https://platform.openai.com/pricing/) |

When the build offers **Open agent session**, start from the saved goal. Review the selected model, destination and included goal data before choosing **Ask the agent**. If an external search is needed, review and authorize it separately, save the result to the original goal, then choose **Use in agent session** where available.

Kareero runs Copilot in a private SDK home with the Copilot CLI's keychain integration disabled. A separate `copilot login` alone is not the documented Kareero route. The SDK may use the current GitHub CLI login; environment tokens and alternate provider settings are not passed to its child. Kareero checks the current login for each model call. If you change the active `gh` account, a later call may use that account, including another round in the same turn. The official runtime's offline fallback was observed with a synthetic `gh`; authenticated subscription use and billing have not been verified by that check.

GitHub CLI can fall back to a plaintext credential file if the system credential store is unavailable. Use `gh auth status` to check the stored location without displaying the token; configure a working system credential store before using this route if it reports plaintext storage. Kareero does not verify how `gh` stored that credential.

Use **Disconnect** on a saved row and **Confirm local disconnect** to disable that connection on this device. Manage Copilot access in GitHub and OpenAI key revocation in your OpenAI API project. Use **Check previous action** if a Settings change stays unconfirmed. Review the refreshed inventory before acknowledging the outcome and starting another change.

### Gmail authorization and delivery

When a build offers Gmail authorization, enable the Gmail API in a Google Cloud project, configure the OAuth consent screen and audience, create a **Desktop app** OAuth client and add permitted test users if the app is in External testing. Under **Gmail**, choose **Set up**, enter the OAuth client ID and choose **Continue to Google consent**. Use only the native protected prompt for a requested client secret. [Gmail desktop client prerequisites](https://developers.google.com/workspace/gmail/api/quickstart/python) · [Desktop OAuth flow](https://developers.google.com/identity/protocols/oauth2/native-app)

Kareero requests identity and `gmail.send`. Review the account, recipient, message and attachments before authorizing a send. Gmail API acceptance and delivery to the recipient are separate outcomes. After an uncertain attempt, a send-only grant cannot inspect Sent mail to confirm it. [Gmail scopes](https://developers.google.com/workspace/gmail/api/auth/scopes)

To revoke the Google grant as well as disabling the local connection, use **Revoke Google access** on the saved Gmail row and review **Confirm Google revocation**. Google may also revoke access for other clients in the same OAuth project. If Kareero cannot confirm revocation, check the grant in your Google account. [Google grant revocation](https://developers.google.com/identity/protocols/oauth2/native-app#tokenrevoke)
