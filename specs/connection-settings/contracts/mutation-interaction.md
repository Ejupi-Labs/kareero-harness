# Connection changes and recovery

This document defines interaction requirements; the native command names and wire
envelopes remain owned by the connection backend. A production action is offered
only when its exact native operation and settlement contract are available.

Each saved connection is acted on by its exact native identity and generation.
Configuration presents only backend-supported providers and fields. API keys are
entered through the native protected surface and never returned to the webview.
Local model names and the permitted loopback destination are non-secret choices.
An account subscription is usable only through an explicitly supported native
provider flow; it does not imply access through another API.

Gmail connection must show the precise requested permission and its purpose
before authorization. Local disconnection and Google revocation are separate
choices with separate confirmations and results. The revocation confirmation must
warn that Google may revoke authorization shared by other clients of the same
OAuth project. Cancel closes the confirmation without an operation.

Each deliberate action has a fresh correlation identity. A waiting or unknown
operation blocks duplicate or conflicting actions across view navigation; a
generic status refresh is not proof of its settlement. The reply to the original
request settles that request whenever it arrives, also after the wait has passed.
A supported explicit check uses the original identity and accepts only its
authoritative native result. A reply for another request, a malformed or
mismatched result, or an unavailable one never enables another write.
The native owner is responsible for a durable or process-owned fence appropriate
to the final lifecycle contract, including restart behavior.

When a confirmation, pending status or result replaces its initiating control,
focus moves to a meaningful stable control or heading only while the same screen
owns focus. Status updates use the existing shell live region; no raw native
error, secret, token, authorization URL or private identity is rendered or
announced. Successful changes are displayed only after authoritative settlement
and a fresh validated snapshot. Failed and cancelled operations retain the last
independently confirmed data and state their actual limits.

## Entering a secret

The page reads `get_secret_entry` once with the connection list, and again on
refresh until it has a valid answer. The native window wins over the terminal. The
read has its own, shorter limit: an answer which never arrives leaves the
connection list and **Disconnect** usable.

| Answer | API key card | Gmail card |
| --- | --- | --- |
| Window | **Set up**. The key is asked in a separate window | **Set up**. A tick box, ticked at first: **Google gave me a client secret. Kareero will ask for it in a separate window, not on this page.** |
| Terminal only | No **Set up**. The card shows the terminal command | **Set up** without the tick box. The editor shows the terminal command for a person who has a secret |
| Neither | **Kareero has no protected way to enter a secret on this computer, so this connection cannot be set up here.** | The same sentence |
| Not readable | **Kareero could not check how a secret is entered on this computer. Choose Refresh status.** | The same sentence |

On a terminal system the API key card says **On this computer Kareero takes the
key in Terminal, not on this page. Run this command as the same user, then choose
Refresh status.**, shows
`~/Applications/Kareero.app/Contents/MacOS/kareero-connection-secret add-openai --model MODEL_ID`
and adds **Replace MODEL_ID with the name of the model. If Kareero is in another
folder, change the start of the command.** The Gmail editor says **Here Kareero
can only try without the client secret. To use the secret, run this in Terminal
as the same user, then choose Refresh status.**, shows
`~/Applications/Kareero.app/Contents/MacOS/kareero-connection-secret connect-gmail --client-id CLIENT_ID`
and adds **Replace CLIENT_ID with your client ID. If Kareero is in another folder,
change the start of the command.**

## What the two editors explain

The API key editor on a window system says **You need an API key from your OpenAI
project and the name of a model it can use. OpenAI bills use of the key to that
project. Models: https://developers.openai.com/api/docs/models** and **Kareero
asks for the key in a separate window, not on this page, and keeps it in your
computer’s password store.**

The Gmail editor has the heading **Get a client ID from Google** and four numbered
steps, with addresses as selectable text.

1. Open https://console.developers.google.com/apis/library, choose or create a
   project, search for the Gmail API and choose Enable.
2. Open https://console.developers.google.com/auth/clients. If Google asks you to
   register your app first, follow its steps. A name such as Kareero helps you
   recognise it.
3. Choose Create client, then the type Desktop app. Give it a name and choose
   Create.
4. Copy the client ID into the field below. Keep the client secret too: Google
   shows it in full only once.

It then says **Kareero then opens Google in your browser. Sign in there and give
the permission to see your email address and to send email. Google may warn that
it has not verified the app.** and **If your Google project is External and in
Testing, Google ends this permission after 7 days. You then need to connect Gmail
again.**

The client ID, the model name and the tick box stay as chosen until a connection
succeeds, so **Set up** shows them again after a failure.

## What a failed connection says

Each sentence states what happened and what to do. `unavailable` is followed by
the request to review the current connections. N is the native consent limit in
minutes.

| Outcome | API key card | Gmail card |
| --- | --- | --- |
| `cancelled` | The key window was closed. OpenAI was not connected. Choose Set up to try again. | The sign-in was cancelled. Gmail was not connected. Choose Set up to try again. |
| `secret_unusable` | The key was empty, too long, or had a space or a character that cannot be used. OpenAI was not connected. Choose Set up and enter the key again. | The client secret was empty, too long, the client ID itself, or had a space or a character that cannot be used. Gmail was not connected. Choose Set up and enter the secret again. |
| `store_missing` | Kareero found no password store it can use, so it did not ask for your key. OpenAI was not connected. On Linux this means your desktop’s password store is not running or has no default keyring. Set that up, then choose Set up to try again. | Kareero found no password store it can use, so it did not open Google. Gmail was not connected. On Linux this means your desktop’s password store is not running or has no default keyring. Set that up, then choose Set up to try again. |
| `store_locked` | Your computer’s password store stayed locked or refused Kareero, so Kareero did not ask for your key. OpenAI was not connected. Unlock the store, then choose Set up to try again. | Your computer’s password store stayed locked or refused Kareero, so Kareero did not open Google. Gmail was not connected. Unlock the store, then choose Set up to try again. |
| `store_timeout` | Your computer’s password store did not answer in time, so Kareero did not ask for your key. OpenAI was not connected. Choose Set up to try again. | Your computer’s password store did not answer in time, so Kareero did not open Google. Gmail was not connected. Choose Set up to try again. |
| `not_stored` | Kareero could not confirm that your computer’s password store saved the key, so OpenAI was not connected. Check that the store is unlocked, then choose Set up to try again. | Kareero could not confirm that your computer’s password store saved what Gmail needs, so Gmail was not connected. A permission you already gave may remain in your Google Account. Check that the store is unlocked, then choose Set up to try again. |
| `entry_unavailable` | Kareero could not open its window for your key, so OpenAI was not connected. Keep Kareero’s window open and choose Set up to try again. | Kareero could not open its window for the client secret, so Gmail was not connected. Keep Kareero’s window open and choose Set up to try again. |
| `no_browser` | Not used | Kareero could not open your web browser, so Gmail was not connected. Choose a default browser in your system settings, then choose Set up to try again. |
| `expired` | Not used | The sign-in was not finished within N minutes. Gmail was not connected. If Google showed an error, follow what its page says. Then choose Set up to try again. |
| `refused` | Kareero refused this setup, so OpenAI was not connected. Choose Set up to try again. | Google did not give Kareero the permission, so Gmail was not connected. Choose Set up to try again. |
| `client_refused` | Not used | Depends on how the secret is entered, see below |
| `left_in_store` | Kareero could not confirm that OpenAI was connected. It could not remove what it had just saved, or it kept it on purpose. If the connections are shown without a new OpenAI connection, an unused entry with your key may remain in your computer’s password store, under a name containing com.ejupilabs.kareero.connections. Your other connections use similar names, so keep their entries. Unlock the store and delete it there, then choose Set up to try again. | Kareero could not confirm that Gmail was connected. It could not remove what it had just saved, or it kept it on purpose. If the connections are shown without a new Gmail connection, an unused entry with your client secret or Google’s permission may remain in your computer’s password store, under a name containing com.ejupilabs.kareero.connections. Your other connections use similar names, so keep their entries. Unlock the store and delete it there. A permission you already gave may also remain in your Google Account. |
| `google_unreachable` | Not used | Google could not be reached or could not finish the sign-in just now. Gmail was not connected. Check your internet connection, then choose Set up to try again. |
| `unsupported` | Kareero cannot make this connection on this computer, so OpenAI was not connected. You can set up a local AI model instead. | Kareero cannot make this connection on this computer, so Gmail was not connected. Check for a newer version of Kareero. |
| `unavailable` | OpenAI was not connected, and Kareero could not find out why. | Gmail was not connected, and Kareero could not find out why. |
| `not_started` | Kareero could not use its own record of connection changes, so it did not make this change. Check that this computer’s disk has free space and can be written to, then try again. | Kareero could not use its own record of connection changes, so it did not make this change. Check that this computer’s disk has free space and can be written to, then try again. |

The `client_refused` sentence starts **Google refused to finish the sign-in, so
Gmail was not connected.** and then leads to the secret on this computer.

- Window, box ticked: **Check that the client is a Desktop app, that the client ID
  is complete, and that you entered its client secret. If you no longer have the
  secret, add a new one on the client’s page at Google. Then choose Set up to try
  again.**
- Window, box unticked: **You connected without a client secret. Choose Set up,
  tick the box for the client secret, and try again. Check also that the client is
  a Desktop app and that the client ID is complete.**
- Terminal only: **This page connects without a client secret. Check that the
  client is a Desktop app and that the client ID is complete. To use the secret,
  run the command below in Terminal with your client ID.** The command of the
  Gmail editor is shown with this sentence.

## What a disconnection or revocation says when the password store gets in the way

| Outcome | Disconnect | Revoke |
| --- | --- | --- |
| `store_locked` | Your computer’s password store is locked or refused Kareero, so nothing was removed and the connection is still saved. Unlock the store, then disconnect again. | Your computer’s password store is locked or refused Kareero, so nothing was removed, Google was not contacted and the connection is still saved. Unlock the store, then revoke again. |
| `store_timeout` | Your computer’s password store did not answer in time, so nothing was removed and the connection is still saved. Disconnect again. | Your computer’s password store did not answer in time, so nothing was removed, Google was not contacted and the connection is still saved. Revoke again. |
| `store_missing` | Kareero found no password store it can use, so nothing was removed and the connection is still saved. Start your password store, then disconnect again. | Kareero found no password store it can use, so nothing was removed, Google was not contacted and the connection is still saved. Start your password store, then revoke again. |
| `left_in_store` | Kareero could not remove everything this connection keeps in your computer’s password store, so the connection is still saved. Unlock the store, then disconnect again. | Not used |
| `revoked_left_in_store` | Not used | Google access was revoked and the connection was disconnected in Kareero, but Kareero could not remove its secrets. Entries may remain in your computer’s password store, under a name containing com.ejupilabs.kareero.connections. Your other connections use similar names, so keep their entries. Delete the unused ones there. |
| `revocation_unconfirmed_left_in_store` | Not used | The connection is turned off in Kareero, but Google did not confirm the revocation, so remove Kareero’s access in your Google Account. Kareero also could not remove its secrets: unlock your computer’s password store, then choose Disconnect to try again. |

The last two wait for the person’s review. A connection whose revocation is
unconfirmed offers **Disconnect** only.

## Actions that wait for a person

The Gmail sign-in and the entry of a key in the native protected window wait for
the person. The page waits for them at least as long as the native side can take
after it sends the person to Google: the time allowed for consent, then the two
requests to Google that complete the sign-in. That limit is one named value in
the interface, and a test compares it with the native limits. Every other action
keeps the short limit. A person typing in a protected window has no time limit,
so the reply that follows the wait still settles the request.

A disconnection or revocation waits the same way, because the password store may
ask for an unlock first.

While the page waits it says what to do, beginning with what happens first.

| Waiting for | Sentence |
| --- | --- |
| A key | If your computer asks you to unlock its password store, unlock it. Then enter your key in the window Kareero opens. To stop, cancel there. |
| A client secret | If your computer asks you to unlock its password store, unlock it. Then enter the client secret in the window Kareero opens. To stop, cancel there. |
| Google, without a secret window | If your computer asks you to unlock its password store, unlock it. Kareero then opens Google in your browser: sign in and give the permission within N minutes. |
| Google's answer | Finish in your browser: sign in to Google and give the permission within N minutes. If no browser page opened, choose Stop sign-in and check your default browser. |
| After the wait for Google | Kareero is no longer waiting for your browser and is finishing the sign-in. If your computer asks you to unlock its password store, unlock it. |
| A disconnection or revocation | Waiting for the connection service… If your computer asks you to unlock its password store, unlock it. |

The minutes the page states are the native limit, and a test compares them.

**Stop sign-in** is offered only while the native side reports `waiting`, so it
always has something to stop. The page asks for that state about twice a second
until a Gmail sign-in is settled or has stopped waiting for Google. From then on
it offers no stop and says that the sign-in is being finished. A previous action found `waiting` when the
page opens offers it too; one found `pending` asks the person to finish or cancel
in the window or terminal which waits. The reply to the original request, or the
explicit check, then reports the outcome, and the page shows that settled result
also when it did not start the request itself. When the native side answers that
it is not waiting for Google, or does not answer, the page says so and keeps
waiting. When no reply arrives within the limit, the page offers the explicit
check.

After the review of a known result which the page did not start itself, it keeps
that result and adds **You can make another change.**

A known result stays known. When the connection list cannot be read after it,
refreshing the status or checking the previous action shows that result again and
never calls it unconfirmed. A check which cannot read the list says so aloud.
Checking the previous action while a review is being saved, and leaving and
returning during the check which follows a busy reply, both end in a page which
accepts the next action.

Leaving the page during the wait neither cancels nor repeats the action. On
return the page shows that it is still waiting, or the outcome with a fresh
inventory. An outcome that arrived while the page was closed is acknowledged
only after it has been shown.

A saved connection that the native side has not tested is shown as set up, with
its availability not checked. It is not called unconfirmed or unavailable. This
holds only while the saved connections are in the current format. Connections in
an older format cannot be used and keep **Not confirmed** and **Unavailable**.

Synthetic tests must cover every outcome on both cards, each answer about secret
entry, stopping a sign-in, separate local disconnect and Google revoke, exact
connection/generation and operation correlation, consent and cancellation,
focus ownership, duplicate activation, unknown and delayed results, navigation,
restart recovery, malformed responses, unsupported capabilities and secret-free
DOM, storage and announcements. Normal-app verification follows once the native
contract and the permitted synthetic fixture are available.
