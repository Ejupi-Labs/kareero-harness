import './connection-settings.css';
import { connectionStateLabel, parseConnectionStatuses, type NativeConnectionRead, type NativeConnectionStatus } from './local-connection-status';
import { createNativeConnectionActions, validGoogleClientId, validModel, validPort, type ConnectionAction, type ActionResult } from './native-connection-actions';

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
  'api-key': 'Connect a supported provider using its native secure-entry flow.',
  'provider-account': 'Sign in only when the provider supports this type of connection.',
  'local-model': 'Choose a supported model running on this device.',
  gmail: 'Connect Gmail only after reviewing the requested permissions.',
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

export function createConnectionSettings(options: {
  service: ConnectionSettingsService;
  onBack: () => void;
  announce: (message: string) => void;
  deadlineMs?: number;
  makeRequestId?: () => string;
}) {
  let host: HTMLElement | null = null, disposed = false, epoch = 0, readSerial = 0;
  let data: ConnectionSnapshot | null = null, loading = false, busy = false;
  let confirmation: ConnectionKind | null = null, message = '', uncertain = false, actionUnconfirmed = false;
  let editor: ConnectionKind | null = null;
  let model = '', port = '11434', clientId = '', useNativeClientSecret = false;
  let nativeConfirm: {action: 'disconnect' | 'revoke'; entry: NativeConnectionStatus} | null = null;
  let nativePending: {requestId: string; action: ConnectionAction} | null = null;
  let checking = false, modelChecking = false, modelMessage = '', modelSerial = 0;
  let reported: {id: string; label: string}[] = [];
  let timer: ReturnType<typeof setTimeout> | null = null;
  const deadline = options.deadlineMs ?? 10_000;
  const button = (label: string, action: string, kind?: ConnectionKind, blocked = false) =>
    `<button type="button" class="button button-secondary" data-connection-action="${action}"${kind ? ` data-kind="${kind}" aria-label="${label} ${names[kind]}"` : ''} data-focus="${action}${kind ? `-${kind}` : ''}"${blocked ? ' aria-disabled="true"' : ''}>${label}</button>`;
  const announce = (text: string) => { if (host && !disposed) options.announce(text); };
  const render = (focus?: string) => {
    if (!host || disposed) return;
    const active = host.ownerDocument.activeElement as HTMLElement | null;
    const owned = !!active && host.contains(active);
    const targetFocus = focus ?? (owned ? active?.dataset.focus : undefined);
    const controlsBlocked = busy || loading || uncertain || modelChecking;
    const rows = kinds.map(kind => {
      const item = data?.connections.find(connection => connection.kind === kind);
      const status = item?.status ?? 'unknown';
      const scopes = (label: string, values: GmailScope[]) => values.length
        ? `<p><strong>${label}:</strong> ${values.map(value => scopeText[value]).join(', ')}</p>` : '';
      const gmail = kind === 'gmail' && item ? scopes('Requested permissions', item.requestedScopes) + scopes('Granted permissions', item.grantedScopes) : '';
      const entries = data?.entries.filter(entry => entry.kind === nativeKinds[kind]) ?? [];
      const configured = entries.length ? `<div class="connection-entries"><h3>Configured connections</h3>${entries.map(entry => {
        const index = data!.entries.indexOf(entry);
        const buttons = options.service.native ? `<div class="actions form-actions"><button type="button" class="button button-secondary" data-connection-action="native-disconnect" data-index="${index}" data-focus="native-disconnect-${index}"${controlsBlocked ? ' aria-disabled="true"' : ''}>Disconnect ${escape(entry.accountLabel ?? entry.model ?? names[kind])}</button>${kind === 'gmail' ? `<button type="button" class="button button-secondary" data-connection-action="native-revoke" data-index="${index}" data-focus="native-revoke-${index}"${controlsBlocked ? ' aria-disabled="true"' : ''}>Revoke Google access for ${escape(entry.accountLabel ?? 'Gmail')}</button>` : ''}</div>` : '';
        return `<article class="connection-entry"><p><strong>${escape(entry.accountLabel ?? entry.model ?? names[kind])}</strong></p><p>${connectionStateLabel(entry.state)}</p>${entry.endpoint ? `<p>Destination: ${escape(entry.endpoint)}</p>` : ''}${buttons}</article>`;
      }).join('')}</div>` : '';
      const primary = item?.canConnect ? button(status === 'connected' ? 'Change connection' : 'Connect', 'connect', kind, controlsBlocked) : '';
      const remove = item?.canDisconnect ? button('Disconnect', 'ask-disconnect', kind, controlsBlocked) : '';
      const confirm = confirmation === kind ? `<div class="feedback" role="group" aria-label="Confirm disconnection"><p>Disconnect ${names[kind]}? Provider-side revocation is confirmed only when reported by the connection service.</p><div class="actions form-actions">${button('Confirm disconnect', 'disconnect', kind, controlsBlocked)}${button('Keep connection', 'cancel', kind, controlsBlocked)}</div></div>` : '';
      const openEditor = options.service.native && item ? button('Set up', 'native-edit', kind, controlsBlocked) : '';
      const choices = reported.length ? `<p>Reported models:</p><ul class="connection-models">${reported.map((row, index) => `<li><button type="button" class="button button-secondary" data-connection-action="native-use-model" data-kind="${kind}" data-index="${index}" data-focus="native-use-model-${index}">Use ${escape(row.label)} (${escape(row.id)})</button></li>`).join('')}</ul>` : '';
      const modelField = `<div class="field"><label for="connection-model">Model identifier</label><input id="connection-model" data-connection-field="model" value="${escape(model)}" maxlength="128" autocomplete="off"></div>`;
      const portField = `<div class="field"><label for="connection-port">Local server port</label><input id="connection-port" data-connection-field="port" inputmode="numeric" value="${escape(port)}" maxlength="5"${modelChecking ? ' readonly' : ''}></div>`;
      const setup = editor === kind ? `<div class="connection-editor" role="group" aria-label="Set up ${names[kind]}">${kind === 'gmail' ? `<p>Google will request identity, email address and permission to send Gmail. Kareero will not read your email.</p><div class="field"><label for="connection-client">Google OAuth client ID</label><input id="connection-client" data-connection-field="clientId" value="${escape(clientId)}" maxlength="256" autocomplete="off"></div><label><input type="checkbox" data-connection-field="nativeSecret"${useNativeClientSecret ? ' checked' : ''}> Enter a client secret in the native protected prompt</label>` : `${kind === 'local-model' ? portField : ''}${modelField}${kind === 'local-model' || kind === 'provider-account' ? `<div class="actions form-actions">${button(modelChecking ? 'Checking models…' : 'Find available models', 'native-models', kind, controlsBlocked || modelChecking)}</div>${modelMessage ? `<p>${escape(modelMessage)}</p>` : ''}${choices}` : ''}${kind === 'api-key' ? '<p>Your key is entered in a protected native prompt, not on this page.</p>' : ''}` }<div class="actions form-actions">${button(kind === 'gmail' ? 'Continue to Google consent' : 'Continue', 'native-submit', kind, controlsBlocked)}${button('Cancel setup', 'native-cancel', kind, controlsBlocked)}</div></div>` : '';
      const entryConfirm = nativeConfirm && nativeKinds[kind] === nativeConfirm.entry.kind ? `<div class="feedback" role="group" aria-label="Confirm ${nativeConfirm.action}"><p>${nativeConfirm.action === 'revoke' ? 'Revoke Google access and disable this local connection? Google may also revoke access for other clients of the same OAuth project.' : `Disconnect ${escape(nativeConfirm.entry.accountLabel ?? nativeConfirm.entry.model ?? names[kind])} on this device? This does not revoke access at the provider.`}</p><div class="actions form-actions">${button(nativeConfirm.action === 'revoke' ? 'Confirm Google revocation' : 'Confirm local disconnect', 'native-confirm', kind, controlsBlocked)}${button('Keep connection', 'native-keep', kind, controlsBlocked)}</div></div>` : '';
      return `<section class="connection-card" aria-labelledby="connection-${kind}"><h2 id="connection-${kind}">${names[kind]}</h2><p class="supporting">${descriptions[kind]}</p><p class="connection-status"><strong>${uncertain ? 'Last confirmed status' : 'Status'}:</strong> ${statusText[status]}</p>${gmail}${configured}${!options.service.native && !item?.canConnect && !item?.canDisconnect ? '<p class="supporting">Changes are unavailable here right now.</p>' : ''}${openEditor ? `<div class="actions form-actions">${openEditor}</div>` : ''}${primary || remove ? `<div class="actions form-actions">${primary}${remove}</div>` : ''}${setup}${confirm}${entryConfirm}</section>`;
    }).join('');
    host.innerHTML = `<section class="connection-settings" aria-labelledby="connection-settings-heading"><h1 id="connection-settings-heading" tabindex="-1" data-focus="heading">AI and Gmail connections</h1><p class="intro">Manage the services you choose to connect. Opening this page does not connect or send anything.</p><div class="actions form-actions">${button('Back to Settings', 'back')}${button(loading ? 'Checking connections…' : 'Refresh status', 'refresh', undefined, loading || (busy && !uncertain))}${nativePending && uncertain ? button(checking ? 'Checking action…' : 'Check previous action', 'native-check', undefined, checking) : ''}</div>${message ? `<div class="feedback" tabindex="-1" data-focus="feedback"><p>${message}</p></div>` : ''}<div class="connection-list">${rows}</div></section>`;
    if (targetFocus && owned) host.querySelector<HTMLElement>(`[data-focus="${targetFocus}"]`)?.focus();
    else if (focus === 'heading') host.querySelector<HTMLElement>('[data-focus="heading"]')?.focus();
  };
  const refresh = async () => {
    if (disposed || loading || (busy && !uncertain)) return;
    const serial = ++readSerial, owner = epoch; loading = true; message = 'Checking connection status…'; render();
    let result: ConnectionSnapshot | null = null;
    let readTimer: ReturnType<typeof setTimeout> | null = null;
    try {
      const timeout = new Promise<null>(resolve => { readTimer = setTimeout(() => resolve(null), deadline); });
      result = snapshot(await Promise.race([options.service.read(), timeout]));
    } catch { /* Do not expose native error text. */ }
    finally { if (readTimer) clearTimeout(readTimer); }
    if (disposed || serial !== readSerial || owner !== epoch) return;
    loading = false;
    if (result) { data = result; uncertain = actionUnconfirmed || busy; message = uncertain ? 'Status refreshed. The previous action remains unconfirmed.' : 'Connection status updated.'; }
    else { uncertain = true; message = 'Connection status is unavailable. Try again.'; }
    render(); announce(message);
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
  const settleNative = async (pending: NonNullable<typeof nativePending>, result: ActionResult) => {
    if (disposed || nativePending !== pending || result.requestId !== pending.requestId) return;
    const mismatch = () => { checking = false; uncertain = true; actionUnconfirmed = true; message = 'The action result did not match the request. Check the same action again.'; render(); announce(message); };
    const success: Record<ConnectionAction['kind'], readonly string[]> = {
      configure: ['configured'], gmail: ['connected'], disconnect: ['disconnected'], revoke: ['revoked', 'revocation_unconfirmed'],
    };
    const failures = ['cancelled', 'expired', 'refused', 'unsupported', 'unavailable', 'connection_changed', 'busy'];
    if (!success[pending.action.kind].includes(result.outcome) && !failures.includes(result.outcome)) { mismatch(); return; }
    if ((result.outcome === 'configured' || result.outcome === 'connected') && !result.connection) { mismatch(); return; }
    if (result.connection && (pending.action.kind === 'disconnect' || pending.action.kind === 'revoke') && result.connection.id !== pending.action.id) { mismatch(); return; }
    if (result.connection && pending.action.kind === 'gmail' && result.connection.kind !== 'gmailSend') { mismatch(); return; }
    if (result.connection && pending.action.kind === 'configure') {
      const expected = {api_key:'apiKey', local_server:'localServer', copilot_subscription:'officialCli'} as const;
      if (result.connection.kind !== expected[pending.action.route.kind]) { mismatch(); return; }
      if (result.outcome === 'configured' && result.connection.model !== pending.action.route.model) { mismatch(); return; }
      if (result.outcome === 'configured' && pending.action.route.kind === 'local_server' && result.connection.endpoint !== `http://127.0.0.1:${pending.action.route.port}`) { mismatch(); return; }
    }
    if (timer) { clearTimeout(timer); timer = null; }
    nativePending = null; busy = false; checking = false; uncertain = false; actionUnconfirmed = false;
    editor = null; nativeConfirm = null;
    const messages: Record<string, string> = {
      configured:'Connection configured.', connected:'Gmail connection authorized.', disconnected:'Connection disconnected on this device.',
      revoked:'Google access revoked and local connection disabled.', revocation_unconfirmed:'Local connection disabled. Google revocation could not be confirmed.',
      cancelled:'No change was confirmed.', expired:'The authorization expired. Review the connection before trying again.',
      refused:'The connection action was refused.', unsupported:'This connection action is not supported on this device.',
      unavailable:'The connection service is unavailable.', connection_changed:'The connection changed. Review its current status.', busy:'Another connection action is in progress.',
    };
    const notice = messages[result.outcome];
    ++readSerial; loading = false;
    await refresh();
    if (!disposed && !nativePending) { message = notice + (uncertain ? ' Connection status could not be refreshed.' : ''); render(); announce(message); }
  };
  const startNative = (action: ConnectionAction) => {
    const native = options.service.native;
    if (!native || disposed || busy || loading || uncertain || nativePending) return;
    let requestId: string;
    try { requestId = (options.makeRequestId ?? (() => crypto.randomUUID()))(); } catch { message = 'Could not start this action safely.'; render(); return; }
    if (!/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(requestId)) { message = 'Could not start this action safely.'; render(); return; }
    const pending = {requestId, action}; nativePending = pending; busy = true; editor = null; nativeConfirm = null;
    message = 'Waiting for the connection service…'; render('feedback'); announce(message);
    timer = setTimeout(() => { if (nativePending !== pending || disposed) return; uncertain = true; actionUnconfirmed = true; message = 'The action is not yet confirmed. Check the same action before making another change.'; render(); announce(message); }, deadline);
    void native.act(requestId, action).then(result => {
      if (result && nativePending === pending && actionUnconfirmed) { message = 'A result arrived after the wait. Check the same action before making another change.'; render(); announce(message); }
      else if (result) void settleNative(pending, result);
      else if (nativePending === pending && !disposed) { uncertain = true; actionUnconfirmed = true; message = 'The action could not be confirmed. Check the same action before making another change.'; render(); announce(message); }
    }).catch(() => { if (nativePending === pending && !disposed) { uncertain = true; actionUnconfirmed = true; message = 'The action could not be confirmed. Check the same action before making another change.'; render(); announce(message); } });
  };
  const checkNative = async () => {
    const pending = nativePending, native = options.service.native;
    if (!pending || !native || checking || disposed) return;
    checking = true; render();
    let checkTimer: ReturnType<typeof setTimeout> | null = null;
    const answer = await Promise.race([native.check(pending.requestId).catch(() => ({state:'unknown' as const,result:null})), new Promise<{state:'unknown';result:null}>(resolve => { checkTimer = setTimeout(() => resolve({state:'unknown',result:null}), deadline); })]);
    if (checkTimer) clearTimeout(checkTimer);
    if (disposed || nativePending !== pending) return;
    checking = false;
    if (answer.state === 'settled') { await settleNative(pending, answer.result); return; }
    uncertain = true; actionUnconfirmed = true;
    message = answer.state === 'pending' ? 'The action is still in progress.' : 'The action remains unconfirmed. No action was repeated.';
    render(); announce(message);
  };
  const findModels = async (kind: ConnectionKind) => {
    const native = options.service.native, number = Number(port), owner = epoch;
    if (!native || modelChecking || busy || loading || uncertain || editor !== kind || (kind !== 'local-model' && kind !== 'provider-account')) return;
    if (kind === 'local-model' && (!/^\d+$/.test(port) || !validPort(number))) { modelMessage = 'Enter a port between 1 and 65535.'; render(); return; }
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
    if ((action === 'native-disconnect' || action === 'native-revoke') && options.service.native && !busy && !loading && !uncertain) {
      const index = Number(target.dataset.index), entry = data?.entries[index];
      if (!Number.isSafeInteger(index) || !entry || (action === 'native-revoke' && entry.kind !== 'gmailSend')) return;
      editor = null; nativeConfirm = {action: action === 'native-revoke' ? 'revoke' : 'disconnect', entry};
      const entryKind = kinds.find(value => nativeKinds[value] === entry.kind)!; render('native-confirm-' + entryKind); return;
    }
    if (!kinds.includes(kind) || busy || loading || uncertain) return;
    if (action === 'native-edit' && options.service.native) { ++modelSerial; modelChecking = false; editor = kind; nativeConfirm = null; reported = []; modelMessage = ''; model = ''; clientId = ''; useNativeClientSecret = false; render(); host?.querySelector<HTMLElement>('[data-connection-field]')?.focus(); return; }
    if (action === 'native-cancel') { ++modelSerial; modelChecking = false; editor = null; reported = []; modelMessage = ''; render('native-edit-' + kind); return; }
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
        if (!validGoogleClientId(clientId)) { message = 'Enter a valid Google OAuth client ID ending in .apps.googleusercontent.com.'; render('feedback'); announce(message); return; }
        startNative({kind:'gmail',clientId,useNativeClientSecret});
      } else {
        if (!validModel(model, kind === 'provider-account') || (kind === 'local-model' && (!/^\d+$/.test(port) || !validPort(Number(port))))) { message = 'Check the model identifier and local server port.'; render('feedback'); announce(message); return; }
        const route = kind === 'local-model' ? {kind:'local_server' as const,port:Number(port),model} : kind === 'provider-account' ? {kind:'copilot_subscription' as const,model} : {kind:'api_key' as const,model};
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
      host = root; ++epoch; host.addEventListener('click', click); host.addEventListener('input', input); host.addEventListener('change', input); render('heading');
      if (!busy) void refresh();
    },
    unmount() { if (!host) return; host.removeEventListener('click', click); host.removeEventListener('input', input); host.removeEventListener('change', input); host = null; ++epoch; ++readSerial; ++modelSerial; loading = false; modelChecking = false; },
    dispose() { this.unmount(); disposed = true; ++readSerial; if (timer) clearTimeout(timer); },
  };
}
