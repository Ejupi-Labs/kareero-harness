import './connection-settings.css';
import type { createLocalLetterModelTest } from './local-letter-model-test';
import { createSavedModelChecks } from './saved-local-model-check';
import { connectionStateLabel, parseConnectionStatuses, type NativeConnectionRead, type NativeConnectionStatus } from './local-connection-status';
import { createNativeConnectionActions, validGoogleClientId, validModel, validPort, type ConnectionAction, type ActionResult, type NewConnectionFailure, type SecretEntry } from './native-connection-actions';

/** Public connection facts only. Secrets and provider error text never cross this interface. */
export type ConnectionKind = 'api-key' | 'provider-account' | 'local-model' | 'gmail';
export type GmailScope = 'read' | 'metadata' | 'compose' | 'send' | 'modify';
export type ConnectionStatus = 'connected' | 'not-connected' | 'unknown' | 'unavailable';
export type ConnectionOperation = 'connect' | 'disconnect';
export interface ConnectionInfo {
  kind: ConnectionKind;
  status: ConnectionStatus;
  canConnect: boolean;
  canDisconnect: boolean;
  requestedScopes: GmailScope[];
  grantedScopes: GmailScope[];
}
export interface ConnectionSnapshot { version: 1; connections: ConnectionInfo[]; entries: NativeConnectionStatus[] }
export type ConnectionResult = 'completed' | 'cancelled' | 'unavailable' | 'unconfirmed';
export interface ConnectionSettingsService {
  /** Read public state only. It must not start a sign-in or connection. */
  read(): Promise<ConnectionSnapshot>;
  /** Native flows own secure entry, authorization, scope and revocation. */
  act(input: { kind: ConnectionKind; operation: ConnectionOperation }): Promise<ConnectionResult>;
  native?: ReturnType<typeof createNativeConnectionActions>;
}

const kinds: readonly ConnectionKind[] = ['api-key', 'provider-account', 'local-model', 'gmail'];
const names: Record<ConnectionKind, string> = {
  'api-key': 'AI API key', 'provider-account': 'AI provider account', 'local-model': 'Local AI model', gmail: 'Gmail',
};
const descriptions: Record<ConnectionKind, string> = {
  'api-key': 'Use a model from OpenAI with your own API key.',
  'provider-account': 'Sign in only when the provider supports this type of connection.',
  'local-model': 'Choose a supported model running on this device.',
  gmail: 'Send applications from your own Gmail address. Kareero will not read your email.',
};
const scopeText: Record<GmailScope, string> = {
  read: 'Read email', metadata: 'Read email metadata', compose: 'Create drafts', send: 'Send email', modify: 'Modify email',
};
const statusText: Record<ConnectionStatus, string> = {
  connected: 'Connected', 'not-connected': 'Not connected', unknown: 'Not confirmed', unavailable: 'Unavailable',
};
const nativeKinds: Record<ConnectionKind, NativeConnectionStatus['kind']> = {
  'api-key': 'apiKey', 'provider-account': 'officialCli', 'local-model': 'localServer', gmail: 'gmailSend',
};
// The native side gives the person this long to answer on Google's page, then
// makes two requests to Google, each limited to the reply time.
const consentMs = 300_000, googleReplyMs = 30_000;
/**
 * How long the page waits for an action that waits for a person: all of the above, and time to
 * store the result. Typing in a protected window has no limit; the later reply is still accepted.
 */
export const personWaitMs = consentMs + 2 * googleReplyMs + 30_000;
const answerWaitMs = 10_000;
// A disconnection or revocation can wait for the password store to be unlocked.
const waitsForPerson = (action: ConnectionAction) => action.kind === 'gmail' || action.kind === 'disconnect' ||
  action.kind === 'revoke' || (action.kind === 'configure' && action.route.kind === 'api_key');
const consentMinutes = consentMs / 60_000;
// How often the page asks whether a Gmail sign-in has begun to wait for Google.
const signInPollMs = 500;
const unlockFirst = 'If your computer asks you to unlock its password store, unlock it.';
const finishingSignIn = `Kareero is no longer waiting for your browser and is finishing the sign-in. ${unlockFirst}`;
const givePermission = `give the permission within ${consentMinutes} minutes.`;
const waitingForGoogle = `Finish in your browser: sign in to Google and ${givePermission} If no browser page opened, choose Stop sign-in and check your default browser.`;
/** What happens first, before a sign-in waits for Google. */
function waitingText(action: ConnectionAction) {
  if (action.kind === 'gmail') return `${unlockFirst} ` + (action.useNativeClientSecret
    ? 'Then enter the client secret in the window Kareero opens. To stop, cancel there.'
    : `Kareero then opens Google in your browser: sign in and ${givePermission}`);
  if (action.kind === 'configure' && action.route.kind === 'api_key') return `${unlockFirst} Then enter your key in the window Kareero opens. To stop, cancel there.`;
  return 'Waiting for the connection service…' + (waitsForPerson(action) ? ` ${unlockFirst}` : '');
}
type SecretKind = 'api-key' | 'gmail';
const secretKind = (action: ConnectionAction): SecretKind | null => action.kind === 'gmail' ? 'gmail'
  : action.kind === 'configure' && action.route.kind === 'api_key' ? 'api-key' : null;
// What a new connection that was not made says. A cause which a kind cannot have has no sentence here.
type Failures = Partial<Record<ActionResult['outcome'], string>> & Record<Exclude<NewConnectionFailure, 'no_browser' | 'client_refused' | 'google_unreachable'>, string>;
const inStore = 'in your computer’s password store, under a name containing com.ejupilabs.kareero.connections';
const keepOthers = 'Your other connections use similar names, so keep their entries.';
const unusedEntryNote = `An unused entry may remain ${inStore}. Kareero was stopped, or could not remove it, while it saved a connection. It tries again when you next change a connection, so unlock your password store before you do. ${keepOthers}`;
const noStore = 'On Linux this means your desktop’s password store is not running or has no default keyring. Set that up, then choose Set up to try again.';
const connectionFailures: {'api-key': Failures; gmail: Failures & Record<NewConnectionFailure, string>} = {
  'api-key': {
    cancelled: 'The key window was closed. OpenAI was not connected. Choose Set up to try again.',
    secret_unusable: 'The key was empty, too long, or had a space or a character that cannot be used. OpenAI was not connected. Choose Set up and enter the key again.',
    store_missing: `Kareero found no password store it can use, so it did not ask for your key. OpenAI was not connected. ${noStore}`,
    store_locked: 'Your computer’s password store stayed locked or refused Kareero, so Kareero did not ask for your key. OpenAI was not connected. Unlock the store, then choose Set up to try again.',
    store_timeout: 'Your computer’s password store did not answer in time, so Kareero did not ask for your key. OpenAI was not connected. Choose Set up to try again.',
    not_stored: 'Kareero could not confirm that your computer’s password store saved the key, so OpenAI was not connected. Check that the store is unlocked, then choose Set up to try again.',
    entry_unavailable: 'Kareero could not open its window for your key, so OpenAI was not connected. Keep Kareero’s window open and choose Set up to try again.',
    refused: 'Kareero refused this setup, so OpenAI was not connected. Choose Set up to try again.',
    unsupported: 'Kareero cannot make this connection on this computer, so OpenAI was not connected. You can set up a local AI model instead.',
    left_in_store: `Kareero could not confirm that OpenAI was connected. It could not remove what it had just saved, or it kept it on purpose. If the connections are shown without a new OpenAI connection, an unused entry with your key may remain ${inStore}. ${keepOthers} Unlock the store and delete it there, then choose Set up to try again.`,
    unavailable: 'OpenAI was not connected, and Kareero could not find out why.',
  },
  gmail: {
    cancelled: 'The sign-in was cancelled. Gmail was not connected. Choose Set up to try again.',
    secret_unusable: 'The client secret was empty, too long, the client ID itself, or had a space or a character that cannot be used. Gmail was not connected. Choose Set up and enter the secret again.',
    store_missing: `Kareero found no password store it can use, so it did not open Google. Gmail was not connected. ${noStore}`,
    store_locked: 'Your computer’s password store stayed locked or refused Kareero, so Kareero did not open Google. Gmail was not connected. Unlock the store, then choose Set up to try again.',
    store_timeout: 'Your computer’s password store did not answer in time, so Kareero did not open Google. Gmail was not connected. Choose Set up to try again.',
    not_stored: 'Kareero could not confirm that your computer’s password store saved what Gmail needs, so Gmail was not connected. A permission you already gave may remain in your Google Account. Check that the store is unlocked, then choose Set up to try again.',
    entry_unavailable: 'Kareero could not open its window for the client secret, so Gmail was not connected. Keep Kareero’s window open and choose Set up to try again.',
    no_browser: 'Kareero could not open your web browser, so Gmail was not connected. Choose a default browser in your system settings, then choose Set up to try again.',
    expired: `The sign-in was not finished within ${consentMinutes} minutes. Gmail was not connected. If Google showed an error, follow what its page says. Then choose Set up to try again.`,
    refused: 'Google did not give Kareero the permission, so Gmail was not connected. Choose Set up to try again.',
    client_refused: 'Google refused to finish the sign-in, so Gmail was not connected. Check that the client is a Desktop app, that the client ID is complete, and that you entered its client secret. If you no longer have the secret, add a new one on the client’s page at Google. Then choose Set up to try again.',
    google_unreachable: 'Google could not be reached or could not finish the sign-in just now. Gmail was not connected. Check your internet connection, then choose Set up to try again.',
    unsupported: 'Kareero cannot make this connection on this computer, so Gmail was not connected. Check for a newer version of Kareero.',
    left_in_store: `Kareero could not confirm that Gmail was connected. It could not remove what it had just saved, or it kept it on purpose. If the connections are shown without a new Gmail connection, an unused entry with your client secret or Google’s permission may remain ${inStore}. ${keepOthers} Unlock the store and delete it there. A permission you already gave may also remain in your Google Account.`,
    unavailable: 'Gmail was not connected, and Kareero could not find out why.',
  },
};
// The refusal by Google leads to the client secret, which each system takes its own way.
const refusedStart = 'Google refused to finish the sign-in, so Gmail was not connected.';
const refusedUnticked = `${refusedStart} You connected without a client secret. Choose Set up, tick the box for the client secret, and try again. Check also that the client is a Desktop app and that the client ID is complete.`;
const refusedInTerminal = `${refusedStart} This page connects without a client secret. Check that the client is a Desktop app and that the client ID is complete. To use the secret, run the command below in Terminal with your client ID.`;
// What a disconnection or revocation says when the password store got in the way.
function removalFailure(kind: 'disconnect' | 'revoke', outcome: ActionResult['outcome']): string | undefined {
  const again = kind === 'revoke' ? 'revoke' : 'disconnect';
  const kept = `so nothing was removed${kind === 'revoke' ? ', Google was not contacted' : ''} and the connection is still saved.`;
  if (outcome === 'store_locked') return `Your computer’s password store is locked or refused Kareero, ${kept} Unlock the store, then ${again} again.`;
  if (outcome === 'store_timeout') return `Your computer’s password store did not answer in time, ${kept} ${again === 'revoke' ? 'Revoke' : 'Disconnect'} again.`;
  if (outcome === 'store_missing') return `Kareero found no password store it can use, ${kept} Start your password store, then ${again} again.`;
  if (kind === 'disconnect') return outcome === 'left_in_store' ? 'Kareero could not remove everything this connection keeps in your computer’s password store, so the connection is still saved. Unlock the store, then disconnect again.' : undefined;
  if (outcome === 'revoked_left_in_store') return `Google access was revoked and the connection was disconnected in Kareero, but Kareero could not remove its secrets. Entries may remain ${inStore}. ${keepOthers} Delete the unused ones there.`;
  if (outcome === 'revocation_unconfirmed_left_in_store') return 'The connection is turned off in Kareero, but Google did not confirm the revocation, so remove Kareero’s access in your Google Account. Kareero also could not remove its secrets: unlock your computer’s password store, then choose Disconnect to try again.';
  return undefined;
}
const noEntry = 'Kareero has no protected way to enter a secret on this computer, so this connection cannot be set up here.';
const unreadEntry = 'Kareero could not check how a secret is entered on this computer. Choose Refresh status.';
// The helper's place in the installed application on the only system which uses it from here.
const helper = '~/Applications/Kareero.app/Contents/MacOS/kareero-connection-secret';
const commandLines = (action: string, replace: string) =>
  `<p><code>${helper} ${action}</code></p><p>${replace} If Kareero is in another folder, change the start of the command.</p>`;
const command = (intro: string, action: string, replace: string) => `<p>${intro}</p>${commandLines(action, replace)}`;
const apiKeyCommand = command('On this computer Kareero takes the key in Terminal, not on this page. Run this command as the same user, then choose Refresh status.',
  'add-openai --model MODEL_ID', 'Replace MODEL_ID with the name of the model.');
const gmailAction = 'connect-gmail --client-id CLIENT_ID', gmailReplace = 'Replace CLIENT_ID with your client ID.';
const gmailCommand = command('Here Kareero can only try without the client secret. To use the secret, run this in Terminal as the same user, then choose Refresh status.',
  gmailAction, gmailReplace);
const gmailSteps = `<h3>Get a client ID from Google</h3><ol class="connection-steps">
  <li>Open https://console.developers.google.com/apis/library, choose or create a project, search for the Gmail API and choose Enable.</li>
  <li>Open https://console.developers.google.com/auth/clients. If Google asks you to register your app first, follow its steps. A name such as Kareero helps you recognise it.</li>
  <li>Choose Create client, then the type Desktop app. Give it a name and choose Create.</li>
  <li>Copy the client ID into the field below. Keep the client secret too: Google shows it in full only once.</li></ol>
  <p>Kareero then opens Google in your browser. Sign in there and give the permission to see your email address and to send email. Google may warn that it has not verified the app.</p>
  <p>If your Google project is External and in Testing, Google ends this permission after 7 days. You then need to connect Gmail again.</p>`;
// The native side tests no saved key or Gmail connection, and reports each as unavailable.
// Connections in an older format are unavailable because they cannot be used.
const stateLabel = (entry: NativeConnectionStatus, older: boolean) => connectionStateLabel(
  !older && entry.state === 'unavailable' && (entry.kind === 'apiKey' || entry.kind === 'gmailSend') ? 'ready' : entry.state);
function savedStatus(entries: NativeConnectionStatus[]) {
  const setUp = entries.some(entry => stateLabel(entry, false) === connectionStateLabel('ready'));
  return setUp ? 'Set up' : stateLabel(entries[0], false);
}

const escape = (value: string) => value.replace(/[&<>"']/g, char => ({'&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;'}[char]!));

/** Supplies a screen without mutation capabilities until native commands are registered. */
export function createReadOnlyConnectionSettingsService(reader: {read(): Promise<NativeConnectionRead>}): ConnectionSettingsService {
  return {
    async read() {
      const result = await reader.read();
      const entries = result.ok ? parseConnectionStatuses(result.connections) : null;
      if (!entries) throw new Error('Connection status unavailable');
      return {version: 1, entries, connections: kinds.map(kind => ({kind,
        status: entries.some(row => row.kind === nativeKinds[kind]) ? 'unknown' as const : 'not-connected' as const,
        canConnect: false, canDisconnect: false, requestedScopes: [], grantedScopes: [],
      }))};
    },
    async act() { return 'unavailable'; },
  };
}

/** Compose the reviewed status reader with explicitly invoked native actions. */
export function createNativeConnectionSettingsService(reader: {read(): Promise<NativeConnectionRead>}, native = createNativeConnectionActions()): ConnectionSettingsService {
  return {...createReadOnlyConnectionSettingsService(reader), native};
}

function exact(value: unknown, keys: string[]): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}
function scopeList(value: unknown): value is GmailScope[] {
  return Array.isArray(value) && value.length <= Object.keys(scopeText).length &&
    value.every(scope => typeof scope === 'string' && Object.hasOwn(scopeText, scope)) && new Set(value).size === value.length;
}
function snapshot(value: unknown): ConnectionSnapshot | null {
  if (!exact(value, ['version', 'connections', 'entries']) || value.version !== 1 || !Array.isArray(value.connections) || value.connections.length !== kinds.length) return null;
  const entries = parseConnectionStatuses(value.entries);
  if (!entries) return null;
  const found = new Set<ConnectionKind>();
  for (const item of value.connections) {
    if (!exact(item, ['kind', 'status', 'canConnect', 'canDisconnect', 'requestedScopes', 'grantedScopes']) ||
      !kinds.includes(item.kind as ConnectionKind) || found.has(item.kind as ConnectionKind) ||
      typeof item.status !== 'string' || !Object.hasOwn(statusText, item.status) ||
      typeof item.canConnect !== 'boolean' || typeof item.canDisconnect !== 'boolean' ||
      !scopeList(item.requestedScopes) || !scopeList(item.grantedScopes)) return null;
    if (item.kind !== 'gmail' && (item.requestedScopes.length || item.grantedScopes.length)) return null;
    if ((item.status === 'unavailable' || item.status === 'unknown') && (item.canConnect || item.canDisconnect)) return null;
    if (item.status === 'not-connected' && item.canDisconnect) return null;
    if (item.kind === 'gmail' && item.canConnect && item.requestedScopes.length === 0) return null;
    found.add(item.kind as ConnectionKind);
  }
  return {version: 1, entries, connections: value.connections.map(item => ({
    kind: item.kind, status: item.status, canConnect: item.canConnect, canDisconnect: item.canDisconnect,
    requestedScopes: [...item.requestedScopes], grantedScopes: [...item.grantedScopes],
  })) as ConnectionInfo[]};
}

// A catalog response may arrive while Stop has focus or the user is copying
// progress. Replace only siblings along the path to the live test panel.
function renderConnections(host: HTMLElement, markup: string, keepTest: boolean) {
  const panel = keepTest && host.querySelector<HTMLElement>(
    ':scope > .connection-settings > .connection-list > [aria-labelledby="connection-local-model"] > .letter-model-test');
  if (!panel) {
    host.innerHTML = markup;
    return;
  }
  const template = host.ownerDocument.createElement('template');
  template.innerHTML = markup;
  const incoming = template.content.querySelector<HTMLElement>('[aria-labelledby="connection-local-model"]')!;
  const card = panel.parentElement!;
  const list = card.parentElement!;
  const incomingList = incoming.parentElement!;
  function replaceSiblings(anchor: HTMLElement, placeholder: HTMLElement) {
    const siblings = Array.from(placeholder.parentElement!.childNodes);
    const index = siblings.indexOf(placeholder);
    while (anchor.previousSibling) anchor.previousSibling.remove();
    while (anchor.nextSibling) anchor.nextSibling.remove();
    anchor.before(...siblings.slice(0, index));
    anchor.after(...siblings.slice(index + 1));
  }
  replaceSiblings(list, incomingList);
  replaceSiblings(card, incoming);
  while (panel.previousSibling) panel.previousSibling.remove();
  panel.before(...incoming.childNodes);
}

export function createConnectionSettings(options: {
  service: ConnectionSettingsService;
  onBack: () => void;
  announce: (message: string) => void;
  deadlineMs?: number;
  savedModelChecks?: boolean;
  letterModelTest?: ReturnType<typeof createLocalLetterModelTest>;
  makeRequestId?: () => string;
}) {
  let host: HTMLElement | null = null, disposed = false, epoch = 0, readSerial = 0;
  let data: ConnectionSnapshot | null = null, loading = false, busy = false;
  let confirmation: ConnectionKind | null = null, message = '', uncertain = false, actionUnconfirmed = false;
  let editor: ConnectionKind | null = null;
  let model = '', port = '11434', clientId = '', useNativeClientSecret = true;
  // What a person chose for a connection which has not succeeded, so Set up can show it again.
  const drafts = new Map<ConnectionKind, {model: string; clientId: string; useNativeClientSecret: boolean}>();
  let secretEntry: SecretEntry | null = null, stopping = false;
  // Whether a stopped connection may have left an entry in the password store.
  let unusedEntry = false;
  let invalidField: 'model' | 'port' | 'clientId' | null = null;
  let nativeConfirm: {action: 'disconnect' | 'revoke'; entry: NativeConnectionStatus} | null = null;
  let nativePending: {requestId: string; action: ConnectionAction} | null = null;
  let reviewNeeded = false, notice = '';
  let checking = false, modelChecking = false, modelMessage = '', modelSerial = 0;
  let markerReady = !options.service.native, markerReading = false, acknowledging = false, inventoryReviewed = false, resolvedNative = false;
  let resolvedResult: ActionResult | null = null;
  // Whether this page's own sign-in waits for Google, and the sign-in found running which was stopped.
  let googleWaiting = false, signInTimer: ReturnType<typeof setTimeout> | null = null, stoppedSignIn: string | null = null;
  // What a settled action which this page did not start came to.
  let recoveredNotice = '', recoveredResult: ActionResult | null = null;
  let catalogState: 'currentOrAbsent' | 'legacyReconnectionRequired' | 'unavailable' = options.service.native ? 'unavailable' : 'currentOrAbsent';
  let legacyConfirmation = false;
  // Whether the shown inventory was read from connections in an older format.
  let olderInventory = false;
  let recoveryId: string | null = null, recoveryState: 'pending' | 'waiting' | 'settled' | 'unknown' | 'unavailable' | null = null;
  const stillRunning = () => recoveryState === 'pending' || recoveryState === 'waiting';
  let reported: {id: string; label: string}[] = [];
  let timer: ReturnType<typeof setTimeout> | null = null;
  // A caller's own limit replaces both of the application's limits.
  const deadline = options.deadlineMs ?? answerWaitMs;
  const savedModels = options.savedModelChecks && options.service.native
    ? createSavedModelChecks(options.service.native.checkSavedLocalModel) : null;
  const button = (label: string, action: string, kind?: ConnectionKind, blocked = false) =>
    `<button type="button" class="button button-secondary" data-connection-action="${action}"${kind ? ` data-kind="${kind}" aria-label="${label} ${names[kind]}"` : ''} data-focus="${action}${kind ? `-${kind}` : ''}"${blocked ? ' aria-disabled="true"' : ''}>${label}</button>`;
  const announce = (text: string) => { if (host && !disposed) options.announce(text); };
  // Only while Google's answer is awaited, so that stopping always ends something.
  const stoppable = () => nativePending ? googleWaiting && !resolvedNative : !!recoveryId && recoveryState === 'waiting';
  const render = (focus?: string) => {
    if (!host || disposed) return;
    const active = host.ownerDocument.activeElement as HTMLElement | null;
    const owned = !!active && host.contains(active);
    const targetFocus = focus ?? (owned ? active?.dataset.focus : undefined);
    const controlsBlocked = busy || loading || uncertain || modelChecking || !markerReady;
    const rows = kinds.map(kind => {
      const item = data?.connections.find(connection => connection.kind === kind);
      const status = item?.status ?? 'unknown';
      const scopes = (label: string, values: GmailScope[]) => values.length
        ? `<p><strong>${label}:</strong> ${values.map(value => scopeText[value]).join(', ')}</p>` : '';
      const gmail = kind === 'gmail' && item ? scopes('Requested permissions', item.requestedScopes) + scopes('Granted permissions', item.grantedScopes) : '';
      const entries = data?.entries.filter(entry => entry.kind === nativeKinds[kind]) ?? [];
      const savedGmailScopes = kind === 'gmail' && entries.length ? '<p>Granted permissions are not available in the saved connection status.</p>' : '';
      const showModels = kind === 'local-model' && savedModels && item &&
        catalogState === 'currentOrAbsent' && !controlsBlocked && !nativePending && !nativeConfirm &&
        !recoveryId && !editor && !confirmation;
      const description = showModels && !entries.length
        ? options.letterModelTest
          ? 'Set up a connection to check a saved server, or test Qwen3 without one.'
          : 'Set up a local model first. You can then check the saved model for cover letter drafting.'
        : descriptions[kind];
      const summary = showModels && entries.some(entry => entry.state === 'ready')
        ? '' : `<p class="connection-status"><strong>${uncertain ? 'Last confirmed status' : 'Status'}:</strong> ${status === 'unknown' && entries.length && !olderInventory ? savedStatus(entries) : statusText[status]}</p>`;
      const configured = entries.length ? `<div class="connection-entries"><h3>Configured connections</h3>${entries.map(entry => {
        const index = data!.entries.indexOf(entry);
        const buttons = options.service.native && catalogState === 'currentOrAbsent' ? `<div class="actions form-actions"><button type="button" class="button button-secondary" data-connection-action="native-disconnect" data-index="${index}" data-focus="native-disconnect-${index}"${controlsBlocked ? ' aria-disabled="true"' : ''}>Disconnect ${escape(entry.accountLabel ?? entry.model ?? names[kind])}</button>${kind === 'gmail' && entry.state !== 'revocationUnconfirmed' ? `<button type="button" class="button button-secondary" data-connection-action="native-revoke" data-index="${index}" data-focus="native-revoke-${index}"${controlsBlocked ? ' aria-disabled="true"' : ''}>Revoke Google access for ${escape(entry.accountLabel ?? 'Gmail')}</button>` : ''}</div>` : '';
        if (showModels && entry.state === 'ready' && entry.model && entry.endpoint) {
          const label = 'saved-model-label-' + index;
          const note = 'saved-model-use-' + index;
          return `<article class="connection-entry connection-local-model" aria-labelledby="${label}">
            <header id="${label}"><strong>${escape(entry.model)}</strong>
              <span>Port ${escape(entry.endpoint.slice(entry.endpoint.lastIndexOf(':') + 1))}</span></header>
            <p class="supporting">Saved on this device · ${escape(entry.endpoint)}</p>
            <div class="saved-model-check" data-model-index="${index}">
              <p id="${note}">Checks the saved server’s settings for cover letters. Sends no applicant text.</p>
              <button type="button" class="button button-secondary" data-connection-action="check-saved-model"
                data-focus="check-saved-model-${index}" aria-describedby="${label} ${note}">Check local model</button>
              <div class="saved-model-reply"><p role="status" aria-atomic="true"></p></div>
            </div>
            ${buttons}
          </article>`;
        }
        return `<article class="connection-entry"><p><strong>${escape(entry.accountLabel ?? entry.model ?? names[kind])}</strong></p><p>${stateLabel(entry, olderInventory)}</p>${entry.endpoint ? `<p>Destination: ${escape(entry.endpoint)}</p>` : ''}${buttons}</article>`;
      }).join('')}</div>` : '';
      const primary = item?.canConnect ? button(status === 'connected' ? 'Change connection' : 'Connect', 'connect', kind, controlsBlocked) : '';
      const remove = item?.canDisconnect ? button('Disconnect', 'ask-disconnect', kind, controlsBlocked) : '';
      const confirm = confirmation === kind ? `<div class="feedback" role="group" aria-label="Confirm disconnection"><p>Disconnect ${names[kind]}? Provider-side revocation is confirmed only when reported by the connection service.</p><div class="actions form-actions">${button('Confirm disconnect', 'disconnect', kind, controlsBlocked)}${button('Keep connection', 'cancel', kind, controlsBlocked)}</div></div>` : '';
      const offered = !!options.service.native && catalogState === 'currentOrAbsent' && !!item;
      const needsSecret = kind === 'api-key' || kind === 'gmail';
      const canEnter = !needsSecret || secretEntry === 'window' || (kind === 'gmail' && secretEntry === 'terminal');
      const openEditor = offered && canEnter ? button('Set up', 'native-edit', kind, controlsBlocked) : '';
      const entryNote = !offered || !needsSecret || canEnter ? ''
        : secretEntry === 'terminal' ? apiKeyCommand : `<p>${secretEntry === 'unavailable' ? noEntry : unreadEntry}</p>`;
      const choices = reported.length ? `<p>Reported models:</p><ul class="connection-models">${reported.map((row, index) => `<li><button type="button" class="button button-secondary" data-connection-action="native-use-model" data-kind="${kind}" data-index="${index}" data-focus="native-use-model-${index}">Use ${escape(row.label)} (${escape(row.id)})</button></li>`).join('')}</ul>` : '';
      const modelField = `<div class="field"><label for="connection-model">Model identifier</label><input id="connection-model" data-focus="native-model" data-connection-field="model" value="${escape(model)}" maxlength="128" autocomplete="off"${invalidField === 'model' ? ' aria-invalid="true" aria-describedby="connection-model-error"' : ''}>${invalidField === 'model' ? '<p id="connection-model-error">Enter a supported model identifier.</p>' : ''}</div>`;
      const portField = `<div class="field"><label for="connection-port">Local server port</label><input id="connection-port" data-focus="native-port" data-connection-field="port" inputmode="numeric" value="${escape(port)}" maxlength="5"${modelChecking ? ' readonly' : ''}${invalidField === 'port' ? ' aria-invalid="true" aria-describedby="connection-port-error"' : ''}>${invalidField === 'port' ? '<p id="connection-port-error">Enter a port between 1 and 65535.</p>' : ''}</div>`;
      const clientField = `<div class="field"><label for="connection-client">Google OAuth client ID</label><input id="connection-client" data-focus="native-client" data-connection-field="clientId" value="${escape(clientId)}" maxlength="256" autocomplete="off"${invalidField === 'clientId' ? ' aria-invalid="true" aria-describedby="connection-client-error"' : ''}>${invalidField === 'clientId' ? '<p id="connection-client-error">Enter a valid Google OAuth client ID ending in .apps.googleusercontent.com.</p>' : ''}</div>`;
      const secretChoice = secretEntry === 'terminal' ? gmailCommand
        : `<label><input type="checkbox" data-connection-field="nativeSecret" data-focus="native-secret"${useNativeClientSecret ? ' checked' : ''}> Google gave me a client secret. Kareero will ask for it in a separate window, not on this page.</label>`;
      const fields = kind === 'gmail' ? gmailSteps + clientField + secretChoice
        : kind === 'api-key' ? `<p>You need an API key from your OpenAI project and the name of a model it can use. OpenAI bills use of the key to that project. Models: https://developers.openai.com/api/docs/models</p>${modelField}<p>Kareero asks for the key in a separate window, not on this page, and keeps it in your computer’s password store.</p>`
        : `${kind === 'local-model' ? portField : ''}${modelField}<div class="actions form-actions">${button(modelChecking ? 'Checking models…' : 'Find available models', 'native-models', kind, controlsBlocked || modelChecking)}</div>${modelMessage ? `<p>${escape(modelMessage)}</p>` : ''}${choices}`;
      const setup = editor === kind && canEnter ? `<div class="connection-editor" role="group" aria-label="Set up ${names[kind]}">${fields}<div class="actions form-actions">${button(kind === 'gmail' ? 'Continue to Google consent' : 'Continue', 'native-submit', kind, controlsBlocked)}${button('Cancel setup', 'native-cancel', kind, controlsBlocked)}</div></div>` : '';
      const entryConfirm = nativeConfirm && nativeKinds[kind] === nativeConfirm.entry.kind ? `<div class="feedback" role="group" aria-label="Confirm ${nativeConfirm.action}"><p>${nativeConfirm.action === 'revoke' ? 'Revoke Google access and disable this local connection? Google may also revoke access for other clients of the same OAuth project.' : `Disconnect ${escape(nativeConfirm.entry.accountLabel ?? nativeConfirm.entry.model ?? names[kind])} on this device? This does not revoke access at the provider.`}</p><div class="actions form-actions">${button(nativeConfirm.action === 'revoke' ? 'Confirm Google revocation' : 'Confirm local disconnect', 'native-confirm', kind, controlsBlocked)}${button('Keep connection', 'native-keep', kind, controlsBlocked)}</div></div>` : '';
      return `<section class="connection-card" aria-labelledby="connection-${kind}"><h2 id="connection-${kind}">${names[kind]}</h2><p class="supporting">${description}</p>${summary}${gmail}${savedGmailScopes}${configured}${!options.service.native && !item?.canConnect && !item?.canDisconnect ? '<p class="supporting">Changes are unavailable here right now.</p>' : ''}${entryNote}${openEditor ? `<div class="actions form-actions">${openEditor}</div>` : ''}${primary || remove ? `<div class="actions form-actions">${primary}${remove}</div>` : ''}${setup}${confirm}${entryConfirm}</section>`;
    }).join('');
    const check = nativePending && uncertain && !resolvedNative ? button(checking ? 'Checking action…' : 'Check previous action', 'native-check', undefined, checking) : '';
    const recover = options.service.native && (!nativePending || resolvedNative) && !markerReady ? button(markerReading ? 'Checking previous action…' : 'Check previous action', 'native-recover', undefined, markerReading) : '';
    const acknowledge = ((nativePending && resolvedNative) || recoveryId) && inventoryReviewed && !stillRunning() ? button(acknowledging ? 'Saving review…' : 'I reviewed the connections', 'native-ack', undefined, acknowledging) : '';
    const stop = stoppable() ? `<div class="actions form-actions">${button('Stop sign-in', 'native-stop', undefined, stopping)}</div>` : '';
    const legacy = catalogState === 'legacyReconnectionRequired' ? `<section class="feedback" aria-labelledby="connection-legacy-heading"><h2 id="connection-legacy-heading">Older connections need a new setup</h2><p>The old connection records and vault entries will be kept. Preparing reconnection disables old connections and requires new setup; it does not reuse credentials or revoke provider access.</p>${!legacyConfirmation ? button('Review reconnection', 'legacy-review', undefined, controlsBlocked) : `<div class="actions form-actions">${button('Prepare reconnection', 'legacy-confirm', undefined, controlsBlocked)}${button('Keep older connections', 'legacy-cancel', undefined, controlsBlocked)}</div>`}</section>` : '';
    const markup = `<section class="connection-settings" aria-labelledby="connection-settings-heading"><h1 id="connection-settings-heading" tabindex="-1" data-focus="heading">AI and Gmail connections</h1><p class="intro">Manage the services you choose to connect. Opening this page does not connect or send anything.</p><div class="actions form-actions">${button('Back to Settings', 'back')}${button(loading ? 'Checking connections…' : 'Refresh status', 'refresh', undefined, loading || markerReading || (busy && !uncertain))}${check}${recover}${acknowledge}</div>${message ? `<div class="feedback" tabindex="-1" data-focus="feedback"><p>${message}</p>${message.startsWith(refusedInTerminal) ? commandLines(gmailAction, gmailReplace) : ''}${stop}</div>` : ''}${unusedEntry ? `<p class="supporting">${unusedEntryNote}</p>` : ''}${legacy}<div class="connection-list">${rows}</div></section>`;
    renderConnections(host, markup, !!options.letterModelTest);
    savedModels?.render(host, data?.entries ?? []);
    options.letterModelTest?.render(host);
    if (owned && active?.closest('.letter-model-test') && host.contains(active)) return;
    // A control that is gone hands its focus to the message, or else the heading.
    if (targetFocus && owned) (host.querySelector<HTMLElement>(`[data-focus="${targetFocus}"]`) ??
      host.querySelector<HTMLElement>('[data-focus="feedback"]') ?? host.querySelector<HTMLElement>('[data-focus="heading"]'))?.focus();
    else if (focus === 'heading') host.querySelector<HTMLElement>('[data-focus="heading"]')?.focus();
  };
  const agreesWithResult = (value: ConnectionSnapshot) => {
    if (!resolvedNative || !resolvedResult || !nativePending) return true;
    if (resolvedResult.outcome === 'prepared') return nativePending.action.kind === 'legacy' && catalogState === 'currentOrAbsent';
    if (resolvedResult.outcome === 'configured' || resolvedResult.outcome === 'connected') {
      const expected = resolvedResult.connection;
      return !!expected && value.entries.some(row => row.id === expected.id && row.generation === expected.generation && row.kind === expected.kind && row.model === expected.model && row.endpoint === expected.endpoint && row.accountLabel === expected.accountLabel);
    }
    if ((resolvedResult.outcome === 'disconnected' || resolvedResult.outcome === 'revoked') && (nativePending.action.kind === 'disconnect' || nativePending.action.kind === 'revoke')) { const id = nativePending.action.id; return !value.entries.some(row => row.id === id); }
    return true;
  };
  // What is certain of a result while the list cannot show what is saved.
  const knownWithoutList = () => {
    const outcome = (resolvedResult ?? recoveredResult)?.outcome;
    if (outcome === 'not_started') return ` ${resultMessages.not_started}`;
    const kept = outcome?.endsWith('left_in_store')
      ? ` An entry may remain ${inStore}: Kareero could not remove it, or kept it on purpose. Delete nothing there until the connections are shown again.` : '';
    return kept + (outcome?.startsWith('revocation_unconfirmed') ? ' Google did not confirm the revocation, so remove Kareero’s access in your Google Account.' : '');
  };
  // Asked beside the list, so that it never holds the list back.
  const readUnusedEntry = async (serial: number) => {
    const found = await options.service.native?.unusedEntry?.();
    if (disposed || serial !== readSerial || found === undefined || found === unusedEntry) return;
    unusedEntry = found; render();
    if (found) announce(unusedEntryNote);
  };
  const refresh = async (allowBusy = false, callerAnnounces = false) => {
    if (disposed || loading || (markerReading && !allowBusy) || (busy && !uncertain && !allowBusy)) return false;
    const serial = ++readSerial, owner = epoch; loading = true; if (recoveryId || resolvedNative) inventoryReviewed = false; message = 'Checking connection status…'; render();
    let result: ConnectionSnapshot | null = null;
    let catalog: typeof catalogState = 'unavailable';
    let readTimer: ReturnType<typeof setTimeout> | null = null;
    try {
      const timeout = new Promise<null>(resolve => { readTimer = setTimeout(() => resolve(null), deadline); });
      const read = async () => {
        const state = options.service.native ? await options.service.native.catalog() : 'currentOrAbsent';
        if (state === 'unavailable') return {state, value:null};
        let value: ConnectionSnapshot | null = null;
        try { value = snapshot(await options.service.read()); } catch { /* Shown as unavailable. */ }
        // Asked until it has been read once: it does not change while the application runs.
        const entry = state === 'currentOrAbsent' && options.service.native && !secretEntry ? options.service.native.secretEntry() : null;
        return {state, value, entry};
      };
      const answer = await Promise.race([read(), timeout]);
      if (answer) {
        catalog = answer.state; result = answer.value;
        // Its limit is its own: an answer which never comes does not take the list away.
        if (answer.entry) {
          if (readTimer) clearTimeout(readTimer);
          secretEntry = await Promise.race([answer.entry, new Promise<null>(resolve => { readTimer = setTimeout(() => resolve(null), deadline / 2); })]);
        }
      }
    } catch { /* Do not expose native error text. */ }
    finally { if (readTimer) clearTimeout(readTimer); }
    if (disposed || serial !== readSerial || owner !== epoch) return false;
    loading = false; catalogState = catalog;
    void readUnusedEntry(serial);
    if (catalog === 'legacyReconnectionRequired') {
      olderInventory = true;
      data = result; inventoryReviewed = !!result && (!!recoveryId || resolvedNative) && agreesWithResult(result); uncertain = !result || actionUnconfirmed || busy || !markerReady;
      // A known result is said here too, as beside the current list.
      const known = resolvedNative ? notice : recoveryState === 'settled' ? recoveredNotice : '';
      message = !result ? 'Older connection status is unavailable. Try again.' + knownWithoutList()
        : resolvedNative && !inventoryReviewed ? 'Current connection status does not match the action result. Refresh it before continuing.'
        : known ? known + ' Review the current connections before continuing.'
        : uncertain ? 'A previous action needs review. Older connections require new setup.' : 'Older connections need a new setup.';
      render(); announce(message); return !!result;
    }
    if (result) {
      olderInventory = false;
      data = result; inventoryReviewed = (!!recoveryId || resolvedNative) && agreesWithResult(result); uncertain = actionUnconfirmed || busy || !markerReady;
      message = resolvedNative && !inventoryReviewed ? 'Current connection status does not match the action result. Refresh it before continuing.'
        : resolvedResult?.outcome === 'revocation_unconfirmed' ? 'Local connection disabled. Google revocation could not be confirmed. Review the current connections before continuing.'
        // A known result stays known while the person has still to review it.
        : resolvedNative ? notice + ' Review the current connections before continuing.'
        : recoveredNotice && recoveryState === 'settled' ? recoveredNotice + ' Review the current connections before continuing.'
        : uncertain ? 'Status refreshed. The previous action remains unconfirmed.' : 'Connection status updated.';
    }
    else { uncertain = true; message = 'Connection status is unavailable. Try again.' + knownWithoutList(); }
    render();
    // The page which shows a known result announces it once, after this read.
    if (!callerAnnounces) announce(message);
    return !!result;
  };
  const act = async (kind: ConnectionKind, operation: ConnectionOperation) => {
    const item = data?.connections.find(value => value.kind === kind);
    if (disposed || busy || loading || uncertain || !item || (operation === 'connect' ? !item.canConnect : !item.canDisconnect || confirmation !== kind)) return;
    const owner = epoch;
    busy = true; confirmation = null; message = 'Waiting for the connection service…'; render('feedback'); announce(message);
    timer = setTimeout(() => { if (!busy || disposed) return; uncertain = true; message = 'The action has not finished. You can return later and check the connection status.'; render(); announce(message); }, deadline);
    let result: ConnectionResult = 'unconfirmed';
    try {
      const answer = await options.service.act({kind, operation});
      if (['completed', 'cancelled', 'unavailable', 'unconfirmed'].includes(answer)) result = answer;
    } catch { /* The outcome may be unknown. */ }
    if (timer) { clearTimeout(timer); timer = null; }
    if (disposed) return;
    busy = false; ++readSerial; loading = false;
    if (owner !== epoch) { actionUnconfirmed = result === 'unconfirmed'; uncertain = true; message = 'Refresh status before making another change.'; render(); return; }
    if (result === 'unconfirmed') { actionUnconfirmed = true; uncertain = true; message = 'The action could not be confirmed. Another change is unavailable until its outcome is confirmed.'; render(); announce(message); return; }
    actionUnconfirmed = false; uncertain = false;
    if (result === 'cancelled') { message = 'No change was confirmed.'; render(); announce(message); return; }
    if (result === 'unavailable') { message = 'This connection action is unavailable. No change was confirmed.'; render(); announce(message); return; }
    await refresh();
  };
  const acknowledgeMarker = async (requestId: string, automatic = false) => {
    const native = options.service.native;
    if (!native || acknowledging || disposed || loading || markerReading || !inventoryReviewed || stillRunning()) return;
    const visibleMessage = message, knownResult = nativePending?.requestId === requestId, recovered = recoveredNotice;
    acknowledging = true; render();
    let ackTimer: ReturnType<typeof setTimeout> | null = null;
    const acknowledged = await Promise.race([native.acknowledge(requestId).catch(() => false), new Promise<boolean>(resolve => { ackTimer = setTimeout(() => resolve(false), deadline); })]);
    if (ackTimer) clearTimeout(ackTimer);
    if (disposed) return;
    acknowledging = false;
    if (nativePending?.requestId !== requestId && recoveryId !== requestId) { render(); return; }
    if (!acknowledged) { markerReady = false; uncertain = true; message = 'The review could not be confirmed. Check the previous action again.'; render(); announce(message); return; }
    nativePending = null; recoveryId = null; recoveryState = null; recoveredNotice = ''; recoveredResult = null; resolvedNative = false; resolvedResult = null;
    markerReady = true; busy = false; uncertain = false; actionUnconfirmed = false; inventoryReviewed = false;
    message = automatic ? visibleMessage : knownResult ? visibleMessage + ' You can make another change.' : recovered ? recovered + ' You can make another change.' : 'The previous action remains unconfirmed. Current connections were reviewed; you can start a new action.'; render(); if (!automatic) announce(message);
  };
  const recoverMarker = async () => {
    const native = options.service.native, owner = epoch;
    if (!native || markerReading || disposed || (nativePending && !resolvedNative)) return;
    markerReading = true; markerReady = false; inventoryReviewed = false; render();
    let markerTimer: ReturnType<typeof setTimeout> | null = null;
    let latest = await Promise.race([native.latest().catch(() => ({state:'unavailable' as const,requestId:null,result:null})), new Promise<{state:'unavailable';requestId:null;result:null}>(resolve => { markerTimer = setTimeout(() => resolve({state:'unavailable',requestId:null,result:null}), deadline); })]);
    if (markerTimer) clearTimeout(markerTimer);
    // A request which ended before it was recorded has no marker, and still has a result.
    if (latest.state === 'none' && !nativePending && recoveryId) {
      const answer = await Promise.race([native.check(recoveryId), new Promise<{state:'unknown';result:null}>(resolve => { markerTimer = setTimeout(() => resolve({state:'unknown',result:null}), deadline); })]);
      if (markerTimer) clearTimeout(markerTimer);
      if (answer.state === 'settled') latest = {state: 'settled', requestId: recoveryId, result: answer.result};
    }
    if (disposed || owner !== epoch) return;
    markerReading = false; stopping = false;
    if (latest.state === 'none') {
      // A known result is kept until the list has been shown beside it. Without
      // the list, this button stays and what is certain stays said. A list which
      // disagrees is said instead of the result.
      const known = resolvedResult ? notice : recoveredNotice;
      let disagrees = false;
      if (known) {
        const read = await refresh(true, true);
        if (disposed || owner !== epoch) return;
        if (!read) { announce(message); return; }
        disagrees = resolvedNative && !inventoryReviewed;
      }
      nativePending = null; resolvedNative = false; resolvedResult = null; recoveryId = null; recoveryState = null; recoveredNotice = ''; recoveredResult = null; busy = false; actionUnconfirmed = false; uncertain = false; markerReady = true;
      if (!known) { await refresh(true); return; }
      inventoryReviewed = false; if (!disagrees) message = known; render(); announce(message); return;
    }
    if (latest.state === 'unavailable') { recoveryState = 'unavailable'; uncertain = true; message = 'Could not check the previous connection action. Try checking again.' + knownWithoutList(); render(); announce(message); return; }
    if (nativePending && nativePending.requestId !== latest.requestId) { uncertain = true; message = 'The previous action could not be matched. Check again.'; render(); announce(message); return; }
    recoveryId = latest.requestId; recoveryState = latest.state; uncertain = true; actionUnconfirmed = true;
    if (latest.state === 'waiting' && nativePending) googleWaiting = true;
    recoveredResult = latest.state === 'settled' && !nativePending ? latest.result : null;
    recoveredNotice = recoveredResult ? recoveredText(recoveredResult) : '';
    const read = await refresh(true);
    if (disposed || owner !== epoch || !read) return;
    // A known result keeps what the read said about it.
    if (latest.state === 'pending' || latest.state === 'waiting') message = 'A previous connection action is still in progress. Check it again.' +
      (nativePending ? '' : latest.state === 'waiting' ? ' It is a sign-in which waits for Google: finish it in your browser, or choose Stop sign-in.'
        : ' If a Kareero window or a terminal is waiting for you, finish or cancel there.');
    else if (!resolvedNative && !recoveredNotice) message = 'A previous connection action needs review. Review the current connections before continuing.';
    else return;
    render(); announce(message);
  };
  const resultMessages: Record<string, string> = {
    configured:'Connection configured.', connected:'Gmail connection authorized.', disconnected:'Connection disconnected on this device.',
    revoked:'Google access revoked and local connection disabled.', revocation_unconfirmed:'Local connection disabled. Google revocation could not be confirmed.',
    prepared:'Older connections were disabled. Set up a new connection when you are ready.',
    not_started:'Kareero could not use its own record of connection changes, so it did not make this change. Check that this computer’s disk has free space and can be written to, then try again.',
    cancelled:'No change was confirmed.', expired:'The authorization expired. Review the connection before trying again.',
    refused:'The connection action was refused.', unsupported:'This connection action is not supported on this device.',
    unavailable:'The connection service is unavailable.', connection_changed:'The connection changed. Review its current status.', busy:'Another connection action is in progress.',
  };
  const googleRefusal = (useNativeClientSecret: boolean) => secretEntry === 'terminal' ? refusedInTerminal
    : useNativeClientSecret ? connectionFailures.gmail.client_refused : refusedUnticked;
  // The result of an action which this page did not start, so it may not know its kind.
  const recoveredText = (result: ActionResult) => {
    const signIn = stoppedSignIn === result.requestId || ['no_browser', 'client_refused', 'google_unreachable', 'expired'].includes(result.outcome);
    if (result.outcome === 'client_refused') return googleRefusal(true);
    const sentence = signIn ? connectionFailures.gmail[result.outcome] : undefined;
    if (sentence) return sentence;
    if (result.outcome === 'cancelled') return 'The previous connection action was cancelled.';
    const revocation = removalFailure('revoke', result.outcome);
    if (result.outcome.endsWith('_left_in_store') && revocation) return revocation;
    if (result.outcome === 'left_in_store') return `The previous connection action may have left a secret. An entry may remain ${inStore}: Kareero could not remove it, or kept it on purpose.`;
    return resultMessages[result.outcome] ?? 'The previous connection action did not finish. A new connection was not made and nothing was removed.';
  };
  // Asks until the sign-in waits for Google, when Stop sign-in has something to
  // stop, and on until it no longer does.
  const watchSignIn = (pending: NonNullable<typeof nativePending>) => {
    signInTimer = setTimeout(async () => {
      const native = options.service.native;
      if (!native || disposed || nativePending !== pending || resolvedNative) return;
      const answer = await native.check(pending.requestId);
      if (disposed || nativePending !== pending || resolvedNative || answer.state === 'settled') return;
      const waiting = answer.state === 'waiting', ended = googleWaiting && answer.state === 'pending';
      if (!ended) watchSignIn(pending);
      if (!ended && (!waiting || googleWaiting)) return;
      googleWaiting = waiting;
      if (!uncertain && !stopping) { message = waiting ? waitingForGoogle : finishingSignIn; render(); announce(message); }
      else render();
    }, signInPollMs);
  };
  const settleNative = async (pending: NonNullable<typeof nativePending>, result: ActionResult) => {
    if (disposed || nativePending !== pending || resolvedNative || result.requestId !== pending.requestId) return;
    const mismatch = () => { checking = false; uncertain = true; actionUnconfirmed = true; message = 'The action result did not match the request. Check the same action again.'; render(); announce(message); };
    const success: Record<ConnectionAction['kind'], readonly string[]> = {
      configure: ['configured'], gmail: ['connected'], disconnect: ['disconnected'], revoke: ['revoked', 'revocation_unconfirmed'], legacy: ['prepared'],
    };
    const newKind = secretKind(pending.action);
    // A new OpenAI or Gmail connection has its own sentence for each cause its card can have.
    const failures = newKind ? ['connection_changed', 'busy', 'not_started'] : ['not_started', 'cancelled', 'expired', 'refused', 'unsupported', 'unavailable', 'connection_changed', 'busy'];
    const failure = pending.action.kind === 'gmail' && result.outcome === 'client_refused' ? googleRefusal(pending.action.useNativeClientSecret)
      : newKind ? connectionFailures[newKind][result.outcome]
      : pending.action.kind === 'disconnect' || pending.action.kind === 'revoke' ? removalFailure(pending.action.kind, result.outcome) : undefined;
    if (!success[pending.action.kind].includes(result.outcome) && !failures.includes(result.outcome) && !failure) { mismatch(); return; }
    if ((result.outcome === 'configured' || result.outcome === 'connected') && !result.connection) { mismatch(); return; }
    if (result.outcome === 'prepared' && result.connection !== null) { mismatch(); return; }
    if (result.connection && (pending.action.kind === 'disconnect' || pending.action.kind === 'revoke') && result.connection.id !== pending.action.id) { mismatch(); return; }
    if (result.connection && pending.action.kind === 'gmail' && result.connection.kind !== 'gmailSend') { mismatch(); return; }
    if (result.connection && pending.action.kind === 'configure') {
      const expected = {api_key:'apiKey', local_server:'localServer', copilot_subscription:'officialCli'} as const;
      if (result.connection.kind !== expected[pending.action.route.kind]) { mismatch(); return; }
      if (result.outcome === 'configured' && result.connection.model !== pending.action.route.model) { mismatch(); return; }
      if (result.outcome === 'configured' && pending.action.route.kind === 'local_server' && result.connection.endpoint !== `http://127.0.0.1:${pending.action.route.port}`) { mismatch(); return; }
    }
    if (timer) { clearTimeout(timer); timer = null; }
    if (result.outcome === 'busy') {
      nativePending = null; resolvedNative = false; checking = false; busy = false; actionUnconfirmed = false;
      markerReady = false; uncertain = true; inventoryReviewed = false;
      message = 'Another connection action prevented this request. Checking its status…'; render(); announce(message);
      await recoverMarker();
      if (!disposed && markerReady && !nativePending && !recoveryId) { message = 'Another action prevented this request. No new change was made.'; render(); announce(message); }
      return;
    }
    // A result that needed a check, or that leaves doubt, waits for the person's review.
    reviewNeeded = actionUnconfirmed || ['revocation_unconfirmed', 'revoked_left_in_store', 'revocation_unconfirmed_left_in_store', 'unavailable', 'connection_changed'].includes(result.outcome);
    busy = true; checking = false; uncertain = true; resolvedNative = true; resolvedResult = result; inventoryReviewed = false;
    editor = null; nativeConfirm = null; stopping = false;
    if (newKind && (result.outcome === 'configured' || result.outcome === 'connected')) drafts.delete(newKind);
    notice = failure ?? resultMessages[result.outcome];
    await showOutcome(pending);
  };
  // Shows a result beside a fresh inventory. A result that nobody has seen is not acknowledged.
  const showOutcome = async (pending: NonNullable<typeof nativePending>) => {
    const owner = epoch;
    ++readSerial; loading = false;
    const read = await refresh(true, true);
    if (disposed || nativePending !== pending || owner !== epoch) return;
    message = !read ? 'The action returned a result, but connection status could not be refreshed.' + knownWithoutList() : !inventoryReviewed ? 'Current connection status does not match the action result. Refresh it before continuing.' : notice + (reviewNeeded ? ' Review the current connections before continuing.' : ''); render(); announce(message);
    if (read && inventoryReviewed && !reviewNeeded && host) await acknowledgeMarker(pending.requestId, true);
  };
  const startNative = (action: ConnectionAction) => {
    const native = options.service.native;
    if (!native || disposed || busy || loading || uncertain || nativePending || !markerReady) return;
    let requestId: string;
    try { requestId = (options.makeRequestId ?? (() => crypto.randomUUID()))(); } catch { message = 'Could not start this action safely.'; render(); return; }
    if (!/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(requestId)) { message = 'Could not start this action safely.'; render(); return; }
    const pending = {requestId, action}; nativePending = pending; stopping = false; googleWaiting = false; recoveredNotice = ''; recoveredResult = null; busy = true; markerReady = false; resolvedNative = false; resolvedResult = null; inventoryReviewed = false; editor = null; nativeConfirm = null; legacyConfirmation = false;
    message = waitingText(action); render('feedback'); announce(message);
    timer = setTimeout(() => { if (nativePending !== pending || disposed) return; uncertain = true; actionUnconfirmed = true; message = 'The action is not yet confirmed. Check the same action before making another change.'; render(); announce(message); }, options.deadlineMs ?? (waitsForPerson(action) ? personWaitMs : answerWaitMs));
    void native.act(requestId, action).then(result => {
      // The reply to this request counts however long it took; settlement ignores any other request.
      if (result && nativePending === pending && !resolvedNative) { actionUnconfirmed = false; void settleNative(pending, result); }
      else if (!result && nativePending === pending && !resolvedNative && !disposed) { uncertain = true; actionUnconfirmed = true; message = 'The action could not be confirmed. Check the same action before making another change.'; render(); announce(message); }
    }).catch(() => { if (nativePending === pending && !resolvedNative && !disposed) { uncertain = true; actionUnconfirmed = true; message = 'The action could not be confirmed. Check the same action before making another change.'; render(); announce(message); } });
    if (action.kind === 'gmail') watchSignIn(pending);
  };
  const checkNative = async () => {
    const pending = nativePending, native = options.service.native;
    if (!pending || !native || checking || disposed) return;
    checking = true; render();
    let checkTimer: ReturnType<typeof setTimeout> | null = null;
    const answer = await Promise.race([native.check(pending.requestId).catch(() => ({state:'unknown' as const,result:null})), new Promise<{state:'unknown';result:null}>(resolve => { checkTimer = setTimeout(() => resolve({state:'unknown',result:null}), deadline); })]);
    if (checkTimer) clearTimeout(checkTimer);
    if (disposed || nativePending !== pending || resolvedNative) return;
    checking = false;
    if (answer.state === 'settled') { await settleNative(pending, answer.result); return; }
    uncertain = true; actionUnconfirmed = true;
    if (answer.state === 'waiting' || answer.state === 'pending') googleWaiting = answer.state === 'waiting';
    message = answer.state === 'pending' || answer.state === 'waiting' ? 'The action is still in progress.' : 'The action remains unconfirmed. No action was repeated.';
    render(); announce(message);
  };
  const stopSignIn = async () => {
    const native = options.service.native, requestId = nativePending?.requestId ?? recoveryId;
    if (!native || !requestId || stopping || disposed || !stoppable()) return;
    stopping = true; message = 'Stopping the sign-in…'; render('feedback'); announce(message);
    let stopTimer: ReturnType<typeof setTimeout> | null = null;
    const answer = await Promise.race([native.stopSignIn(requestId), new Promise<'unconfirmed'>(resolve => { stopTimer = setTimeout(() => resolve('unconfirmed'), deadline); })]);
    if (stopTimer) clearTimeout(stopTimer);
    // The result of the sign-in itself, when it has arrived, is the better answer.
    if (disposed || !stoppable() || (nativePending?.requestId ?? recoveryId) !== requestId) return;
    if (answer === 'stopping') {
      // The waiting request reports the end. A page which lost it has to ask.
      if (nativePending) return;
      stoppedSignIn = requestId;
      message = 'The sign-in is stopping. Choose Check previous action to see how it ended.';
    } else {
      stopping = false;
      message = answer === 'not_waiting'
        ? 'There is no sign-in here that can be stopped. If a Kareero window or a terminal is waiting for you, cancel there. Otherwise wait for the result.'
        : 'Kareero could not confirm that the sign-in was stopped. Choose Stop sign-in again.';
    }
    render(); announce(message);
  };
  const findModels = async (kind: ConnectionKind) => {
    const native = options.service.native, number = Number(port), owner = epoch;
    if (!native || modelChecking || busy || loading || uncertain || editor !== kind || (kind !== 'local-model' && kind !== 'provider-account')) return;
    if (kind === 'local-model' && (!/^\d+$/.test(port) || !validPort(number))) { invalidField = 'port'; message = 'Enter a port between 1 and 65535.'; render('native-port'); announce(message); return; }
    invalidField = null;
    const serial = ++modelSerial;
    modelChecking = true; modelMessage = 'Checking models…'; reported = []; render();
    let modelTimer: ReturnType<typeof setTimeout> | null = null;
    const answer = await Promise.race([native.models(kind === 'local-model' ? {kind:'local_server', port:number} : {kind:'copilot_subscription'}).catch(() => ({outcome:'unavailable' as const,models:[]})), new Promise<{outcome:'unavailable';models:[]}>(resolve => { modelTimer = setTimeout(() => resolve({outcome:'unavailable',models:[]}), deadline); })]);
    if (modelTimer) clearTimeout(modelTimer);
    if (disposed || owner !== epoch || serial !== modelSerial || editor !== kind) return;
    modelChecking = false; reported = answer.models;
    modelMessage = answer.outcome === 'available' ? (reported.length ? 'Choose a reported model identifier.' : 'No models were reported.')
      : answer.outcome === 'unsupported' ? 'Model discovery is not supported on this device.'
      : answer.outcome === 'refused' ? 'Model discovery was refused.' : 'Could not list models on this device.';
    render(); announce(modelMessage);
  };
  const click = (event: Event) => {
    const target = event.target instanceof Element ? event.target.closest<HTMLButtonElement>('[data-connection-action]') : null;
    if (!target || !host?.contains(target) || target.getAttribute('aria-disabled') === 'true') return;
    const action = target.dataset.connectionAction, kind = target.dataset.kind as ConnectionKind;
    if (action === 'back') { options.onBack(); return; }
    if (action === 'refresh') { void refresh(); return; }
    if (action === 'native-check') { void checkNative(); return; }
    if (action === 'native-stop') { void stopSignIn(); return; }
    if (action === 'native-recover') { void recoverMarker(); return; }
    if (action === 'native-ack') { const id = nativePending?.requestId ?? recoveryId; if (id) void acknowledgeMarker(id); return; }
    if (action === 'legacy-review' && catalogState === 'legacyReconnectionRequired' && markerReady && !busy && !loading && !uncertain) { legacyConfirmation = true; render('legacy-confirm'); return; }
    if (action === 'legacy-cancel') { legacyConfirmation = false; render('legacy-review'); return; }
    if (action === 'legacy-confirm' && legacyConfirmation && catalogState === 'legacyReconnectionRequired') { startNative({kind:'legacy'}); return; }
    if ((action === 'native-disconnect' || action === 'native-revoke') && options.service.native && !busy && !loading && !uncertain) {
      const index = Number(target.dataset.index), entry = data?.entries[index];
      if (!Number.isSafeInteger(index) || !entry || (action === 'native-revoke' && entry.kind !== 'gmailSend')) return;
      editor = null; nativeConfirm = {action: action === 'native-revoke' ? 'revoke' : 'disconnect', entry};
      const entryKind = kinds.find(value => nativeKinds[value] === entry.kind)!; render('native-confirm-' + entryKind); return;
    }
    if (!kinds.includes(kind) || busy || loading || uncertain || !markerReady) return;
    if (action === 'native-edit' && options.service.native) { ++modelSerial; modelChecking = false; editor = kind; invalidField = null; nativeConfirm = null; reported = []; modelMessage = ''; const kept = drafts.get(kind); model = kept?.model ?? ''; clientId = kept?.clientId ?? ''; useNativeClientSecret = kept?.useNativeClientSecret ?? true; render(); host?.querySelector<HTMLElement>('[data-connection-field]')?.focus(); return; }
    if (action === 'native-cancel') { ++modelSerial; modelChecking = false; editor = null; invalidField = null; reported = []; modelMessage = ''; render('native-edit-' + kind); return; }
    if (action === 'native-models') { void findModels(kind); return; }
    if (action === 'native-use-model' && editor === kind) { const choice = reported[Number(target.dataset.index)]; if (!choice) return; model = choice.id; render(); host?.querySelector<HTMLElement>('[data-connection-field="model"]')?.focus(); return; }
    if (action === 'native-keep') { nativeConfirm = null; render('native-edit-' + kind); return; }
    if (action === 'native-confirm' && nativeConfirm) {
      const {entry, action: operation} = nativeConfirm;
      if (!data?.entries.some(row => row.id === entry.id && row.generation === entry.generation && row.kind === entry.kind) || nativeKinds[kind] !== entry.kind) return;
      startNative(operation === 'revoke' ? {kind:'revoke',id:entry.id,generation:entry.generation} : {kind:'disconnect',id:entry.id,generation:entry.generation,connectionKind:entry.kind === 'gmailSend' ? 'gmail' : 'provider'}); return;
    }
    if (action === 'native-submit' && editor === kind && !modelChecking) {
      if (kind === 'gmail') {
        if (!validGoogleClientId(clientId)) { invalidField = 'clientId'; message = 'Enter a valid Google OAuth client ID ending in .apps.googleusercontent.com.'; render('native-client'); announce(message); return; }
        invalidField = null;
        drafts.set(kind, {model, clientId, useNativeClientSecret});
        startNative({kind:'gmail',clientId,useNativeClientSecret: secretEntry === 'window' && useNativeClientSecret});
      } else {
        if (kind === 'local-model' && (!/^\d+$/.test(port) || !validPort(Number(port)))) { invalidField = 'port'; message = 'Enter a port between 1 and 65535.'; render('native-port'); announce(message); return; }
        if (!validModel(model, kind === 'provider-account')) { invalidField = 'model'; message = 'Enter a supported model identifier.'; render('native-model'); announce(message); return; }
        invalidField = null;
        const route = kind === 'local-model' ? {kind:'local_server' as const,port:Number(port),model} : kind === 'provider-account' ? {kind:'copilot_subscription' as const,model} : {kind:'api_key' as const,model};
        if (kind === 'api-key') drafts.set(kind, {model, clientId, useNativeClientSecret});
        startNative({kind:'configure',route});
      }
      return;
    }
    if (action === 'connect') void act(kind, 'connect');
    else if (action === 'ask-disconnect' && data?.connections.some(item => item.kind === kind && item.canDisconnect)) { confirmation = kind; render('disconnect-' + kind); }
    else if (action === 'cancel') { confirmation = null; render('ask-disconnect-' + kind); }
    else if (action === 'disconnect') void act(kind, 'disconnect');
  };
  const input = (event: Event) => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement) || !host?.contains(target)) return;
    if (target.dataset.connectionField === 'model') model = target.value;
    else if (target.dataset.connectionField === 'port') { port = target.value; ++modelSerial; modelChecking = false; reported = []; modelMessage = ''; }
    else if (target.dataset.connectionField === 'clientId') clientId = target.value;
    else if (target.dataset.connectionField === 'nativeSecret') useNativeClientSecret = target.checked;
  };
  return {
    mount(root: HTMLElement) {
      if (disposed || host) return;
      savedModels?.mount(root);
      options.letterModelTest?.mount(root);
      host = root; ++epoch; host.addEventListener('click', click); host.addEventListener('input', input); host.addEventListener('change', input); render('heading');
      if (options.service.native && !nativePending) { markerReady = false; markerReading = false; void recoverMarker(); }
      else if (nativePending && resolvedNative) void showOutcome(nativePending);
      else if (!busy || uncertain) void refresh();
    },
    unmount() { if (!host) return; savedModels?.unmount(); options.letterModelTest?.unmount(); host.removeEventListener('click', click); host.removeEventListener('input', input); host.removeEventListener('change', input); host = null; ++epoch; ++readSerial; ++modelSerial; loading = false; modelChecking = false; markerReading = false; },
    dispose() { this.unmount(); disposed = true; ++readSerial; if (timer) clearTimeout(timer); if (signInTimer) clearTimeout(signInTimer); },
  };
}
