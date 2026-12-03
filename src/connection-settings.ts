import './connection-settings.css';
import { connectionStateLabel, parseConnectionStatuses, type NativeConnectionRead, type NativeConnectionStatus } from './local-connection-status';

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
}) {
  let host: HTMLElement | null = null, disposed = false, epoch = 0, readSerial = 0;
  let data: ConnectionSnapshot | null = null, loading = false, busy = false;
  let confirmation: ConnectionKind | null = null, message = '', uncertain = false, actionUnconfirmed = false;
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
    const controlsBlocked = busy || loading || uncertain;
    const rows = kinds.map(kind => {
      const item = data?.connections.find(connection => connection.kind === kind);
      const status = item?.status ?? 'unknown';
      const scopes = (label: string, values: GmailScope[]) => values.length
        ? `<p><strong>${label}:</strong> ${values.map(value => scopeText[value]).join(', ')}</p>` : '';
      const gmail = kind === 'gmail' && item ? scopes('Requested permissions', item.requestedScopes) + scopes('Granted permissions', item.grantedScopes) : '';
      const entries = data?.entries.filter(entry => entry.kind === nativeKinds[kind]) ?? [];
      const configured = entries.length ? `<div class="connection-entries"><h3>Configured connections</h3>${entries.map(entry => `<article class="connection-entry"><p><strong>${escape(entry.accountLabel ?? entry.model ?? names[kind])}</strong></p><p>${connectionStateLabel(entry.state)}</p>${entry.endpoint ? `<p>Destination: ${escape(entry.endpoint)}</p>` : ''}</article>`).join('')}</div>` : '';
      const primary = item?.canConnect ? button(status === 'connected' ? 'Change connection' : 'Connect', 'connect', kind, controlsBlocked) : '';
      const remove = item?.canDisconnect ? button('Disconnect', 'ask-disconnect', kind, controlsBlocked) : '';
      const confirm = confirmation === kind ? `<div class="feedback" role="group" aria-label="Confirm disconnection"><p>Disconnect ${names[kind]}? Provider-side revocation is confirmed only when reported by the connection service.</p><div class="actions form-actions">${button('Confirm disconnect', 'disconnect', kind, controlsBlocked)}${button('Keep connection', 'cancel', kind, controlsBlocked)}</div></div>` : '';
      return `<section class="connection-card" aria-labelledby="connection-${kind}"><h2 id="connection-${kind}">${names[kind]}</h2><p class="supporting">${descriptions[kind]}</p><p class="connection-status"><strong>${uncertain ? 'Last confirmed status' : 'Status'}:</strong> ${statusText[status]}</p>${gmail}${configured}${!item?.canConnect && !item?.canDisconnect ? '<p class="supporting">Changes are unavailable here right now.</p>' : ''}${primary || remove ? `<div class="actions form-actions">${primary}${remove}</div>` : ''}${confirm}</section>`;
    }).join('');
    host.innerHTML = `<section class="connection-settings" aria-labelledby="connection-settings-heading"><h1 id="connection-settings-heading" tabindex="-1" data-focus="heading">AI and Gmail connections</h1><p class="intro">Manage the services you choose to connect. Opening this page does not connect or send anything.</p><div class="actions form-actions">${button('Back to Settings', 'back')}${button(loading ? 'Checking connections…' : 'Refresh status', 'refresh', undefined, loading || (busy && !uncertain))}</div>${message ? `<div class="feedback" tabindex="-1" data-focus="feedback"><p>${message}</p></div>` : ''}<div class="connection-list">${rows}</div></section>`;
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
  const click = (event: Event) => {
    const target = event.target instanceof Element ? event.target.closest<HTMLButtonElement>('[data-connection-action]') : null;
    if (!target || !host?.contains(target) || target.getAttribute('aria-disabled') === 'true') return;
    const action = target.dataset.connectionAction, kind = target.dataset.kind as ConnectionKind;
    if (action === 'back') { options.onBack(); return; }
    if (action === 'refresh') { void refresh(); return; }
    if (!kinds.includes(kind) || busy || loading || uncertain) return;
    if (action === 'connect') void act(kind, 'connect');
    else if (action === 'ask-disconnect' && data?.connections.some(item => item.kind === kind && item.canDisconnect)) { confirmation = kind; render('disconnect-' + kind); }
    else if (action === 'cancel') { confirmation = null; render('ask-disconnect-' + kind); }
    else if (action === 'disconnect') void act(kind, 'disconnect');
  };
  return {
    mount(root: HTMLElement) {
      if (disposed || host) return;
      host = root; ++epoch; host.addEventListener('click', click); render('heading');
      if (!busy) void refresh();
    },
    unmount() { if (!host) return; host.removeEventListener('click', click); host = null; ++epoch; ++readSerial; loading = false; },
    dispose() { this.unmount(); disposed = true; ++readSerial; if (timer) clearTimeout(timer); },
  };
}
