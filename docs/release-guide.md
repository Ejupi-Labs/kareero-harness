# Get started with Kareero

Build and run Kareero from source using the Node.js, Rust and Tauri prerequisites in the README. If Releases has an archive for your operating system and CPU, you can use the installation instructions below. [Run from source](../README.md#run-from-source) · [Releases](https://github.com/Ejupi-Labs/kareero-harness/releases)

## Install and recover

| Platform | Start here |
| --- | --- |
| Linux | Use the archive for your architecture and the system WebKitGTK 4.1 and GTK3 libraries. Verify the archive checksum, extract it, then run `./linux_install.py install` as the user who will use Kareero. Start Kareero from the desktop application menu. [Linux installation and recovery](../tools/distribution/linux-install.txt) |
| Windows ARM64 | Install Microsoft Edge WebView2 Runtime, extract the complete ZIP and run the unsigned **Kareero Setup.exe** for your user. Open the installed **Kareero.exe**. [Windows installation and recovery](../tools/windows-installation.txt) |
| macOS Apple Silicon | Use the app bundle when provided for that release, or build it with the macOS and Tauri prerequisites. Check the release notes for the signing and distribution terms of that bundle. [Platform and packaging](../README.md#platform-and-packaging) |

Close the app before upgrading or rolling back. The program and its user data have separate lifecycles. The previous program still needs a compatible data schema to open the retained data. On Linux, a paired browser follows the program: an update or a rollback also changes the small program which the browser starts. [Linux installation and recovery](../tools/distribution/linux-install.txt) · [Windows installation and recovery](../tools/windows-installation.txt)

## Copying, restoring or moving your data

Some records name the folder where they were saved. They do not carry over when you copy Kareero's data folder, restore it from a backup or move it to another disk. The original folder stays as it is. Kareero still opens your saved goals from the copy. The records listed below are not used there.

On Linux, these do not carry over:

- your applicant profile and the writing directions saved with it
- followed companies, with their drafts and application history
- applications recorded as sent elsewhere, private company notes and employer exclusions
- assessments of openings that Kareero had verified
- saved criteria for a Panta search. In the goal's Panta search, choose **Saved criteria** to read them, then remove them or save new ones.
- the pairing of a browser, if the data folder now has another path. When you install Kareero for your data there, the installer says how to pair the browser again.

On every system, these do not carry over:

- the record behind a letter saved as a Word file
- the check of a search that had not finished

The OpenAI API key, the Google client secret and the Gmail permission are not in the data folder. Kareero keeps them in your system's password store, so a copy on another computer or user account does not have them. Set those connections up again there in **Settings → Connections**.

Portal passwords saved under **Settings → Portal passwords** are in the system's password store too, on Windows, Linux and macOS. A copy on another computer or user account has the list of your sign-ins without their passwords. Enter each password again there. On Windows, choose **Replace password** on that page. On Linux and macOS, run this in a terminal and follow its questions: `~/.local/bin/kareero-cli portal-passwords replace` on Linux, `/Applications/Kareero.app/Contents/MacOS/kareero-cli portal-passwords replace` on macOS.

On Windows there is one exception: in such a copy, you cannot replace the password of a sign-in whose registration is prepared, pending or uncertain. Choose **Remove** for it. If it was prepared, you can then prepare the registration again. If it was pending or uncertain, make sure you have an account on the portal and know its password, then choose **Add sign-in**.

## Work from a saved goal

1. Open **Today → Create a goal**. Save a title and an optional aim. Reopen the goal to work on its saved searches and listings.
2. Select a saved listing before assessing or drafting materials. For a live Swiss search, review the goal, source and search inputs before you authorize the request.
3. For local role suggestions, use a compatible single-model llama.cpp server listening on `127.0.0.1`. Choose it from **Suggest role terms** for the goal, then review what will be sent to the model. Manual entry remains available.

**Following a company.** **Followed companies** opens on Linux only. In a saved goal, open it and choose **Follow a company**. A looked-up page can be followed for five minutes. If Kareero answers **Not saved**, your reason is still in the form: choose **Look up official source** again, then **Follow company**. If the follow is unconfirmed, choose **Check this follow** before you try anything else.

**A follow which was interrupted.** If Kareero was closed while you followed your first company, **Followed companies** can offer **Set up followed companies again**, when nothing was saved, or **Finish the interrupted save**, when your company was saved. Setting up again can add an entry which earlier versions of Kareero do not know. An earlier version then cannot open this Career profile at all. Nothing is lost, and this version and later ones open it, so don't go back to an earlier version afterwards. The page says so beside the button when it applies.

## Search and apply from a goal

1. In **Career profile**, confirm the facts you want to use. Open **Settings → Career documents → Choose a file**, select your CV or letter, check its filename and version, then choose **Import this file**. Importing keeps a copy on your device. For **Search online**, set up **Settings → Connections → AI API key** with an OpenAI project key and a model that supports web search through the Responses API. You can search, assess vacancies and prepare a local application packet before connecting Gmail.
2. Open the saved goal and choose **Open agent session**. Under **Opportunities**, choose **Choose a source → Search online**. Enter search terms, an interval, an expiry and limits. Select **Assess vacancies against my criteria** to specify requirements, preferences, confirmed facts and what to do with missing information. Review the exact provider, query and spending limits before choosing **Authorize campaign**.
3. Choose **Run due search**. To have Kareero check sources after each search, select **Automatically process supported official postings after each search** when setting up the campaign. You can also choose **Open retained candidates** after a search to review the listed sources and authorize their checks for that search. The source review shows which job boards Kareero can verify. The campaign shortlist shows each assessment with its evidence. For an older campaign, use **Browse campaigns from the start** and **Next campaign page** to open its results or run settings.
4. On an eligible result, choose **Prepare application** and check the publication. Choose the documents and their roles, review the packet and select **Save this packet**. Reopening its review shows the exact saved versions. When a previous assessment was authorized only for evaluation, Kareero asks for a separate adoption decision before opening the packet.
5. Choose **Review application channels**. To use a supported published email destination, connect the sending account in **Settings → Connections** and complete Google’s Gmail send consent for that account. **Review with Gmail** opens the application's individual review. Check the recipient, account, text and attachments, then approve and send once. For a supported hosted Lever form on Windows with Chrome, follow the Companion setup and site-access prompts. Inspect the official form, review the entries and files, approve placement, then choose **Approve and submit once** when the form is ready.
6. Reopen the same application to check its outcome. An accepted Gmail request has a provider message ID. A portal confirmation needs evidence from the portal. If the result is uncertain, use the status check for that attempt. Checking leaves the original attempt in place.

**Searching Swiss postings with Panta.** In the goal’s agent session, choose **Opportunities → Choose a source → Open Panta search**. Review the search terms and canton, then choose **Search with Panta**. This search does not require an AI account. When a result has incomplete location evidence, **Keep source to verify** makes its source available under **Sources to verify** after restart. On a retained source or a saved Panta listing, choose **Verify and assess**. Review your criteria, the official source to be read and the assessment. If the vacancy is eligible, choose **Review shortlist addition → Add to shortlist**. In the same goal, **Application materials → Review campaign documents** opens the packet picker. Save the packet and choose **Use packet for Gmail review** to review the individual application when the official posting supplies a supported email instruction.

**Preparing a document.** From an eligible vacancy’s packet, choose **Prepare a document from confirmed facts** for a CV variant or a cover letter. Set **Document language** to the language of your text, for example `en` or `fr-CH`. Choose the confirmed facts and saved narrative to include, then choose **Review draft text**. The selected text keeps its original wording. Check the wording and its sources. **Save this document** gives the DOCX a version you can select alongside an imported original. Kareero assembles these drafts on your device.

**What Kareero puts on a CV or a letter.** By itself Kareero writes the job title, the passage and the facts you chose. To have your name and the ways an employer can reach you on new documents, open **Career profile → Name and contact details**, fill in what you want and choose **Save contact details**. Every field is optional, and an empty field adds nothing. A CV then starts with your name, email, phone, place and other lines, above the job title. A letter ends with them, after its closing. The review of a document says what Kareero did not add.

To leave something out, empty its field and save before you prepare the document. A document which you already prepared keeps what it holds. A saved CV draft offers **Use my new contact details**, which puts the saved ones in their place, or takes them off when you have emptied every field. A letter is prepared again. Kareero does not change the files you imported and does not check what they hold.

The details stay in Kareero's data folder on your device, and Kareero does not add them to a request to a model or to a search. Contact details which you write inside a fact are part of that fact and go with it. An earlier version of Kareero cannot open a document which holds your contact details; it leaves it unchanged, and this version opens it again.

**Delegating future applications.** Open **Applications → Manage Gmail approvals** in the goal and choose the campaign. Approvals that name one employer are not offered in this version, because Kareero cannot send for them. An earlier one is shown as **Cannot send in this version** and you can revoke it. It still keeps its employer out of the approval below until you choose **Include this employer again**.

To let Kareero apply to employers it finds later, select **Allow sending to new verified employers**. Kareero can send only for an eligible, verified Greenhouse posting with one active instruction to send a CV to one published address. Enter exact email domains if you want to limit recipients. Leaving the field blank allows the address in a qualifying instruction on any domain. An employer with an earlier separate approval stays outside it until you include that employer. Review the sending account, CV version, literal subject and message, frequency, total attempt limit and expiry. Choose **Approve sending to new verified employers** to authorize future sends within those terms. Other postings remain available for individual review.

**Checking delegated applications.** An approval reads **Active** only when a running worker has checked it in the last five minutes. **Approved, cannot send now** names what stops it: the Gmail account or its sign-in, the computer’s password store, the campaign, your excluded employers or the approved document. **Approved, no recent check** means that no check of the approval is recorded in the last few minutes, or none yet. A running worker checks within about a minute, then choose **Refresh**. If none is running, the approval says how to start one. After you disconnect Gmail or sign in again, revoke the approval and approve a new one. An approval which is running or paused also shows its **Background execution** status. **Earliest time allowed by this approval** is not a promised sending time, because a qualifying vacancy and a running worker are also needed. Open **Run settings** to check campaign permission and the worker, then **Back to Gmail approvals** to refresh. Under **Attempts**, new submissions show the posting, actual recipient, document version and outcome. A Gmail reference identifies a request accepted by the provider. An uncertain attempt stays in the history, and Kareero does not send it again. Vacancies which your excluded employers made Kareero pass by are listed on the approval, the latest twenty at most. Use **Pause approval** or **Revoke approval** to stop new attempts.

**Starting the agent on Windows.** Open **Search online → Run settings** for the campaign and choose **Allow background search**. Under **Worker on this device**, choose **Review start at sign-in**, then **Enable start at sign-in**. Use **Start worker now** to start working before your next sign-in. Check for **Worker running**. Opening the desktop alone leaves the worker in its current state. With the window closed, a running worker and background permission for the campaign let due searches continue while the user is signed in. To send a delegated Gmail application, Kareero also needs a valid Google connection for the approved sender and a matching active employer approval. Reconnect in **Settings → Connections** if Google requires consent again. You can pause the individual campaign or the worker for the device in Run settings.

**Running the worker for one PowerShell session.** For a campaign with **Allow background search** enabled, you can start a worker for the current session independently of the sign-in task. With the default Windows installation, open PowerShell under the same Windows account and run this command.

```powershell
'{"version":1,"pollSeconds":30}' | & "$env:LOCALAPPDATA\Programs\Kareero\kareero-cli.exe" campaign worker
```

Keep that PowerShell window open. The worker checks for due work at 30-second intervals. Each campaign uses its approved schedule and limits. Press **Ctrl+C** in the same window to stop the session worker.

**Running the worker on Linux.** Open **Run settings** for the campaign and choose **Allow background search**. Then run this command in a terminal of your own desktop session, with an unlocked Secret Service, and keep the terminal open. Kareero does not start the worker by itself on Linux.

```sh
echo '{"version":1,"pollSeconds":30}' | ~/.local/bin/kareero-cli campaign worker
```

If you run Kareero with a custom `XDG_DATA_HOME`, set the same value in that terminal. Press **Ctrl+C** there to stop the worker. On macOS, run `/Applications/Kareero.app/Contents/MacOS/kareero-cli campaign worker` with the same input.

## Connections

Open **Settings → Connections** to see saved connections. A configured connection records your settings. The verification matrix lists the paths observed in testing. [Release support and verification](release-support.md)

| Connection | Setup and costs |
| --- | --- |
| Local model | Start a compatible single-model llama.cpp server on `127.0.0.1`. Under **Local AI model**, choose **Set up**, enter its port and choose **Find available models**. Select the reported model and choose **Continue**. This route runs on your device without provider inference charges. |
| GitHub Copilot | On Windows ARM64, Linux ARM64 or Linux x86-64, install the official native Copilot CLI **1.0.120** and the GitHub CLI (`gh`). Put both on the PATH inherited by Kareero. As the same user, run `gh auth login --hostname github.com` with eligible GitHub access and a working system credential store. In **AI provider account**, choose **Set up** and **Find available models**, select an eligible model and choose **Continue**. GitHub manages the plan, allowances and any charges. [Copilot CLI 1.0.120](https://github.com/github/copilot-cli/releases/tag/v1.0.120) · [GitHub CLI sign-in](https://cli.github.com/manual/gh_auth_login) · [GitHub billing](https://docs.github.com/en/copilot/concepts/billing-and-usage/individuals/billing) |
| OpenAI API | Create a project key and choose a model available to that API project that supports **strict Structured Outputs on Chat Completions**. On Linux and Windows, choose **AI API key → Set up**, enter the model identifier, choose **Continue** and enter the key only in the window Kareero opens. The Linux window has not yet been checked in a built package. On macOS, use the installed `kareero-connection-secret` helper as the same user. It prompts for the key without showing it, and Linux packages include it too. OpenAI bills API usage to your API project. [Terminal setup and removal](../tools/distribution/terminal-connection.md) · [Model catalog](https://developers.openai.com/api/docs/models) · [Structured Outputs](https://developers.openai.com/api/docs/guides/structured-outputs?api-mode=chat) · [OpenAI API pricing](https://platform.openai.com/pricing/) |

Kareero verifies the Copilot executable’s SHA-256, runtime version and protocol version. It starts the runtime in a private SDK home with the Copilot CLI’s keychain integration disabled and accepts the current GitHub CLI login for `github.com`. Environment tokens and alternate provider settings stay outside the runtime. Kareero checks the login during model discovery and at each model call. If you change the active `gh` account, even another round in the same turn can use the new account. The official runtime’s offline fallback was observed with a synthetic `gh`. Authenticated subscription use and billing remain unverified. [Copilot adapter verification](release-support.md#copilot-adapter-update)

Use `gh auth status --active --hostname github.com` to check the credential storage location for the active account. GitHub CLI can fall back to a plaintext file when the system credential store is unavailable. If it reports plaintext storage, configure a working system credential store before using this route. [GitHub CLI sign-in and storage](https://cli.github.com/manual/gh_auth_login) · [GitHub CLI authentication status](https://cli.github.com/manual/gh_auth_status)

For a local server, **Find available models** reads `/v1/models`. For OpenAI, check your API project’s model list and the official page for your chosen model. Discovery shows reported model identifiers. A successful agent response exercises Chat Completions with a strict JSON Schema. If the project and the model page both list a dated snapshot, enter that exact identifier to avoid depending on an unmapped alias. Authenticated OpenAI requests and API billing remain unverified. [OpenAI model catalog](https://developers.openai.com/api/docs/models)

On Linux or macOS, build the terminal helper separately if you run Kareero from source. From the repository root, run the following in the same user session as the app.

```sh
cargo build --manifest-path src-tauri/Cargo.toml --locked --release -p provider-connections --bin kareero-connection-secret
helper="$PWD/src-tauri/target/release/kareero-connection-secret"
```

Use this `helper` path with the commands in the terminal guide. Open Kareero once first. If you run Kareero with a custom Linux `XDG_DATA_HOME`, set the same value for the helper. After connecting, refresh **Settings → Connections**. [Terminal setup and removal](../tools/distribution/terminal-connection.md)

Start from a saved goal and choose **Open agent session**. Enter what you want the agent to do in **Instruction for this goal** and choose a **Model connection**. To search the goal’s saved vacancies first, select **Search saved vacancies before asking the model** and review the search terms. Choose **Review model request** to inspect the destination and the data it will receive, then choose **Ask the agent**. For a live Swiss search, authorize the external request separately. Save its result to the original goal before choosing **Use in agent session** on that saved result.

Use **Disconnect** on a saved row and **Confirm local disconnect** to disable that connection on the device. Manage Copilot access in GitHub and OpenAI key revocation in your OpenAI API project. The terminal helper can also disconnect an OpenAI or Gmail connection using its current connection ID and generation. If a Settings change stays unconfirmed, use **Check previous action** and review the refreshed inventory before acknowledging the outcome. [Terminal disconnect and recovery commands](../tools/distribution/terminal-connection.md)

### Gmail authorization and delivery

To set up Gmail, you need a client ID from your own Google Cloud project. [Enable the Gmail API](https://console.developers.google.com/apis/library), configure the consent screen and audience, [create a client](https://console.developers.google.com/auth/clients) of the type **Desktop app** and add permitted test users if the app is in External testing. Google shows the client secret in full only when the client is created, so keep it then. [Gmail desktop client prerequisites](https://developers.google.com/workspace/gmail/api/quickstart/python) · [Desktop OAuth flow](https://developers.google.com/identity/protocols/oauth2/native-app)

On Linux and Windows, choose **Set up** under **Gmail**, enter the client ID, leave the client secret box ticked if Google gave you one, and continue. Kareero asks for the secret in a window of its own, then opens Google in your browser. The Linux window has not yet been checked in a built package. On macOS, run `connect-gmail` with the [terminal helper](../tools/distribution/terminal-connection.md) to use a client secret. The sign-in waits for 5 minutes and you can stop it.

If your Google project is External and in Testing, Google ends the permission after 7 days. You then need to connect Gmail again.

Kareero stores the client secret and the Gmail refresh token in the system credential store. Use a desktop session with a password store: on Linux a running Secret Service with a default keyring, for example GNOME Keyring, or oo7 on Fedora 45; on macOS an accessible Keychain. Copy a secret alone, and clear your clipboard history after pasting. A crash dump taken while Kareero holds a secret can contain it; Kareero does not change your system's crash settings.

Kareero requests identity and `gmail.send`. [Gmail scopes](https://developers.google.com/workspace/gmail/api/auth/scopes)

1. In the goal’s agent session, go to **Opportunities**. If the vacancy is missing, choose **Search saved vacancies** first. Choose the **Use** button for the vacancy, then choose **Open application packet** under **Application materials**.
2. Select the confirmed facts to include and review your wording. Choose **Review CV and cover letter**, inspect both documents, then choose **Save reviewed version** and **Use this version in agent session**. This CV and cover letter hold only the name and contact details which you type in **Name** and **Contact details** on that page, not the ones saved in Career profile. Leave a field empty to keep it off.
3. Under **Applications**, choose your connected **Gmail account**, enter the **Recipient email**, **Subject** and **Message**, then choose **Review application**. Verify the account, recipient, message and both attachments. Choose **Approve this application** to grant permission for that attempt, then **Send approved application**.

Gmail API acceptance and delivery to the recipient are separate outcomes. If Kareero shows **Submission unconfirmed**, use **Check this attempt**. The send-only grant leaves Sent mail unread, so the attempt can stay unconfirmed. Checking makes no additional submission. The observed delivery checks used a controlled transport. Production OAuth and delivery remain unverified.

To revoke the Google grant as well as disabling the local connection, use **Revoke Google access** on the saved Gmail row and review **Confirm Google revocation**. Google may also revoke access for other clients in the same OAuth project. If Kareero cannot confirm revocation, check the grant in your Google account. [Google grant revocation](https://developers.google.com/identity/protocols/oauth2/native-app#tokenrevoke)
