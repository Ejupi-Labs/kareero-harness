// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createConnectionSettings, createReadOnlyConnectionSettingsService, type ConnectionInfo, type ConnectionSettingsService, type ConnectionSnapshot } from './connection-settings';
import { createConnectionStatusReader } from './local-connection-status';

const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
const deferred = <T>() => { let resolve!: (value: T) => void; const promise = new Promise<T>(done => { resolve = done; }); return {promise, resolve}; };
const info = (kind: ConnectionInfo['kind'], changes: Partial<ConnectionInfo> = {}): ConnectionInfo => ({
  kind, status: 'not-connected', canConnect: true, canDisconnect: false, requestedScopes: [], grantedScopes: [], ...changes,
});
const initial = (): ConnectionSnapshot => ({version: 1, entries: [], connections: [
  info('api-key'), info('provider-account', {status: 'unavailable', canConnect: false}), info('local-model'),
  info('gmail', {requestedScopes: ['metadata', 'read']}),
]});
function setup(service: ConnectionSettingsService, deadlineMs = 20) {
  const host = document.createElement('main'); document.body.append(host);
  const onBack = vi.fn(), announce = vi.fn();
  const controller = createConnectionSettings({service, onBack, announce, deadlineMs});
  controller.mount(host);
  const element = (action: string, kind?: string) => host.querySelector<HTMLButtonElement>(`[data-connection-action="${action}"]${kind ? `[data-kind="${kind}"]` : ''}`);
  const click = (action: string, kind?: string) => { const target = element(action, kind); expect(target).not.toBeNull(); target!.focus(); target!.click(); };
  return {host, onBack, announce, controller, element, click};
}
afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); localStorage.clear(); sessionStorage.clear(); });

describe('connection settings', () => {
  it('opens read-only, presents verified availability and Gmail scopes, and goes back', async () => {
    const service = {read: vi.fn(async () => initial()), act: vi.fn<ConnectionSettingsService['act']>()};
    const ui = setup(service); await tick();
    expect(service.read).toHaveBeenCalledTimes(1); expect(service.act).not.toHaveBeenCalled();
    expect(ui.host.querySelector('h1')?.textContent).toBe('AI and Gmail connections');
    expect(ui.host.textContent).toContain('Requested permissions: Read email metadata, Read email');
    expect(ui.host.textContent).toContain('Unavailable');
    expect(ui.element('connect', 'provider-account')).toBeNull();
    expect(ui.element('connect', 'api-key')?.getAttribute('aria-label')).toBe('Connect AI API key');
    expect(ui.element('connect', 'gmail')?.getAttribute('aria-label')).toBe('Connect Gmail');
    ui.click('back'); expect(ui.onBack).toHaveBeenCalledOnce(); ui.controller.dispose();
  });

  it('presents each native entry without implying connectivity or enabling unavailable actions', async () => {
    const entries = [
      {id:'11111111-1111-4111-8111-111111111111', generation:'22222222-2222-4222-8222-222222222222', kind:'localServer', state:'ready', model:'example-model', endpoint:'http://127.0.0.1:1234', credentialPresent:null, accountLabel:null},
      {id:'33333333-3333-4333-8333-333333333333', generation:'22222222-2222-4222-8222-222222222222', kind:'gmailSend', state:'revocationUnconfirmed', model:null, endpoint:null, credentialPresent:null, accountLabel:'person@example.invalid'},
    ];
    const list = vi.fn(async () => entries);
    const service = createReadOnlyConnectionSettingsService(createConnectionStatusReader(list));
    const ui = setup(service); await tick();
    expect(list).toHaveBeenCalledOnce(); expect(ui.host.textContent).toContain('example-model');
    expect(ui.host.textContent).toContain('Configured. Availability not checked');
    expect(ui.host.textContent).toContain('person@example.invalid'); expect(ui.host.textContent).toContain('Revocation not confirmed');
    expect(ui.element('connect', 'gmail')).toBeNull(); expect(ui.element('ask-disconnect', 'gmail')).toBeNull();
    expect(ui.host.textContent).not.toContain(entries[0].id); ui.controller.dispose();
  });

  it('runs one explicit native connect without accepting or storing a key in the webview', async () => {
    const result = deferred<'completed'>(); let reads = 0;
    const service = {read: vi.fn(async () => { const state = initial(); if (++reads > 1) state.connections[0] = info('api-key', {status: 'connected', canConnect: false, canDisconnect: true}); return state; }), act: vi.fn(() => result.promise)};
    const ui = setup(service); await tick(); ui.click('connect', 'api-key');
    expect(service.act).toHaveBeenCalledExactlyOnceWith({kind: 'api-key', operation: 'connect'});
    ui.element('connect', 'api-key')?.click(); expect(service.act).toHaveBeenCalledTimes(1);
    expect(ui.host.querySelector('input, textarea')).toBeNull();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('feedback');
    result.resolve('completed'); await tick();
    expect(ui.host.textContent).toContain('Connected'); expect(ui.element('ask-disconnect', 'api-key')).not.toBeNull();
    expect(localStorage.length).toBe(0); expect(sessionStorage.length).toBe(0); ui.controller.dispose();
  });

  it('requires a separate disconnect confirmation and supports cancel', async () => {
    const state = initial(); state.connections[3] = info('gmail', {status:'connected', canConnect:false, canDisconnect:true, grantedScopes:['metadata']});
    const service = {read: vi.fn(async () => state), act: vi.fn<ConnectionSettingsService['act']>(async () => 'cancelled')};
    const ui = setup(service); await tick();
    expect(ui.host.textContent).toContain('Granted permissions: Read email metadata');
    ui.click('ask-disconnect', 'gmail'); expect(service.act).not.toHaveBeenCalled();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('disconnect-gmail');
    ui.click('cancel', 'gmail'); expect(service.act).not.toHaveBeenCalled();
    ui.click('ask-disconnect', 'gmail'); ui.click('disconnect', 'gmail'); await tick();
    expect(service.act).toHaveBeenCalledExactlyOnceWith({kind:'gmail', operation:'disconnect'});
    expect(ui.host.textContent).toContain('No change was confirmed.'); ui.controller.dispose();
  });

  it('does not render unrecognized native data or raw exception text', async () => {
    const secret = 'SYNTHETIC_SECRET_MUST_NOT_APPEAR';
    const service = {read: vi.fn(async () => ({...initial(), token: secret} as unknown as ConnectionSnapshot)), act: vi.fn<ConnectionSettingsService['act']>()};
    const ui = setup(service); await tick();
    expect(ui.host.textContent).toContain('Connection status is unavailable'); expect(ui.host.innerHTML).not.toContain(secret);
    expect(ui.element('connect', 'api-key')).toBeNull();
    service.read.mockRejectedValueOnce(new Error(secret)); ui.click('refresh'); await tick();
    expect(ui.host.innerHTML).not.toContain(secret); expect(ui.announce.mock.calls.flat().join(' ')).not.toContain(secret);
    ui.controller.dispose();
  });

  it('can recover a failed read without treating it as an outstanding write', async () => {
    let reads = 0;
    const service = {read: vi.fn(async () => { if (++reads === 1) throw new Error('unavailable'); return initial(); }), act: vi.fn<ConnectionSettingsService['act']>()};
    const ui = setup(service); await tick(); expect(ui.host.textContent).toContain('Connection status is unavailable');
    ui.click('refresh'); await tick(); expect(ui.element('connect', 'api-key')?.hasAttribute('aria-disabled')).toBe(false); ui.controller.dispose();
  });

  it('refuses Gmail connection if the requested permissions are missing or unknown', async () => {
    for (const scopes of [[], ['unexpected-scope']]) {
      const state = initial(); state.connections[3].requestedScopes = scopes as ConnectionInfo['requestedScopes'];
      const service = {read: vi.fn(async () => state), act: vi.fn<ConnectionSettingsService['act']>()};
      const ui = setup(service); await tick();
      expect(ui.host.textContent).toContain('Connection status is unavailable');
      expect(ui.element('connect', 'gmail')).toBeNull(); expect(service.act).not.toHaveBeenCalled(); ui.controller.dispose();
    }
  });

  it('does not treat an ordinary status refresh as settlement of an uncertain action', async () => {
    const service = {read: vi.fn(async () => initial()), act: vi.fn<ConnectionSettingsService['act']>(async () => 'unconfirmed')};
    const ui = setup(service); await tick(); ui.click('connect', 'local-model'); await tick();
    expect(ui.host.textContent).toContain('could not be confirmed'); expect(ui.element('connect', 'local-model')?.getAttribute('aria-disabled')).toBe('true');
    ui.element('connect', 'local-model')?.click(); expect(service.act).toHaveBeenCalledTimes(1);
    ui.click('refresh'); await tick(); expect(ui.element('connect', 'local-model')?.getAttribute('aria-disabled')).toBe('true');
    expect(ui.host.textContent).toContain('The previous action remains unconfirmed.'); ui.controller.dispose();
  });

  it('allows a read during a delayed action without unlocking it or accepting an older read afterward', async () => {
    vi.useFakeTimers();
    const pending = deferred<'completed'>(), oldRead = deferred<ConnectionSnapshot>(); let reads = 0;
    const connected = initial(); connected.connections[0] = info('api-key', {status:'connected', canConnect:false, canDisconnect:true});
    const service = {read: vi.fn(() => ++reads === 1 ? Promise.resolve(initial()) : reads === 2 ? oldRead.promise : Promise.resolve(connected)), act: vi.fn(() => pending.promise)};
    const ui = setup(service, 20); await tick(); ui.click('connect', 'api-key'); await vi.advanceTimersByTimeAsync(21);
    ui.click('refresh'); await tick(); expect(service.read).toHaveBeenCalledTimes(2);
    ui.element('connect', 'api-key')?.click(); expect(service.act).toHaveBeenCalledTimes(1);
    pending.resolve('completed'); await tick(); expect(service.read).toHaveBeenCalledTimes(3);
    oldRead.resolve(initial()); await tick();
    expect(ui.element('ask-disconnect', 'api-key')).not.toBeNull(); expect(ui.element('connect', 'api-key')).toBeNull();
    ui.controller.dispose(); vi.useRealTimers();
  });

  it('ignores a stale status response across unmount and remount', async () => {
    const old = deferred<ConnectionSnapshot>(); let reads = 0;
    const newer = initial(); newer.connections[2] = info('local-model', {status:'connected', canConnect:false, canDisconnect:true});
    const service = {read: vi.fn(() => ++reads === 1 ? old.promise : Promise.resolve(newer)), act: vi.fn<ConnectionSettingsService['act']>()};
    const ui = setup(service); ui.controller.unmount(); ui.controller.mount(ui.host); await tick();
    old.resolve(initial()); await tick();
    expect(ui.element('ask-disconnect', 'local-model')).not.toBeNull(); expect(ui.element('connect', 'local-model')).toBeNull(); ui.controller.dispose();
  });

  it('keeps an in-flight action fenced across navigation and requires a fresh check', async () => {
    const pending = deferred<'completed'>();
    const service = {read: vi.fn(async () => initial()), act: vi.fn(() => pending.promise)};
    const ui = setup(service); await tick(); ui.click('connect', 'api-key'); ui.controller.unmount(); ui.controller.mount(ui.host);
    ui.element('connect', 'api-key')?.click(); expect(service.act).toHaveBeenCalledTimes(1);
    pending.resolve('completed'); await tick();
    expect(ui.host.textContent).toContain('Refresh status before making another change.');
    expect(ui.element('connect', 'api-key')?.getAttribute('aria-disabled')).toBe('true');
    ui.click('refresh'); await tick(); expect(ui.element('connect', 'api-key')?.hasAttribute('aria-disabled')).toBe(false); ui.controller.dispose();
  });
});
