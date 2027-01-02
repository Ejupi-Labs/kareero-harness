// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createConnectionSettings, createNativeConnectionSettingsService, createReadOnlyConnectionSettingsService, type ConnectionInfo, type ConnectionSettingsService, type ConnectionSnapshot } from './connection-settings';
import { createConnectionStatusReader } from './local-connection-status';
import { createNativeConnectionActions } from './native-connection-actions';

const tick = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
const deferred = <T>() => { let resolve!: (value: T) => void; const promise = new Promise<T>(done => { resolve = done; }); return {promise, resolve}; };
const info = (kind: ConnectionInfo['kind'], changes: Partial<ConnectionInfo> = {}): ConnectionInfo => ({
  kind, status: 'not-connected', canConnect: true, canDisconnect: false, requestedScopes: [], grantedScopes: [], ...changes,
});
const windowEntry = {nativeEntry: true, terminalEntry: false};
const withCatalog = (call: NonNullable<Parameters<typeof createNativeConnectionActions>[0]>, entry: () => unknown = () => windowEntry, unused: () => unknown = () => false) => createNativeConnectionActions((name,args) =>
  name === 'get_provider_catalog_state' ? Promise.resolve('currentOrAbsent') : name === 'get_secret_entry' ? Promise.resolve(entry())
    : name === 'has_unused_password_entry' ? Promise.resolve(unused()) : call(name,args));
const nativeFor = (call: NonNullable<Parameters<typeof createNativeConnectionActions>[0]>) => withCatalog((name,args) => {
  if ((name === 'read_provider_connection_action' && (args!.input as {requestId:string|null}).requestId === null) || name === 'acknowledge_provider_connection_action') return Promise.resolve({requestId:null,state:'none',result:null});
  return call(name,args);
});
const initial = (): ConnectionSnapshot => ({version: 1, entries: [], connections: [
  info('api-key'), info('provider-account', {status: 'unavailable', canConnect: false}), info('local-model'),
  info('gmail', {requestedScopes: ['metadata', 'read']}),
]});
// Pass null to keep the limits the application itself uses.
function setup(service: ConnectionSettingsService, deadlineMs: number | null = 20) {
  const host = document.createElement('main'); document.body.append(host);
  const onBack = vi.fn(), announce = vi.fn();
  const controller = createConnectionSettings({service, onBack, announce, deadlineMs: deadlineMs ?? undefined});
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
    expect(ui.host.textContent).toContain('Granted permissions are not available in the saved connection status.');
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

  it('discloses Gmail scopes and keeps local disconnect distinct from explicit Google revocation', async () => {
    const entry = {id:'11111111-1111-4111-8111-111111111111', generation:'22222222-2222-4222-8222-222222222222', kind:'gmailSend', state:'ready', model:null, endpoint:null, credentialPresent:true, accountLabel:'person@example.invalid'};
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async (_command, args) => ({requestId:(args!.input as {requestId:string}).requestId, outcome:'cancelled', connection:null}));
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => [entry]), nativeFor(invoke))); await tick(); await tick();
    ui.click('native-edit','gmail');
    expect(ui.host.textContent).toContain('permission to see your email address and to send email');
    expect(ui.host.querySelector('input[type="password"]')).toBeNull();
    ui.click('native-cancel','gmail'); expect(invoke).not.toHaveBeenCalled();
    const disconnect = ui.host.querySelector<HTMLButtonElement>('[data-connection-action="native-disconnect"]')!;
    disconnect.focus(); disconnect.click();
    expect(ui.host.textContent).toContain('does not revoke access at the provider');
    ui.click('native-keep','gmail'); expect(invoke).not.toHaveBeenCalled();
    const revoke = ui.host.querySelector<HTMLButtonElement>('[data-connection-action="native-revoke"]')!;
    revoke.focus(); revoke.click();
    expect(ui.host.textContent).toContain('other clients of the same OAuth project');
    expect(document.activeElement?.getAttribute('data-focus')).toBe('native-confirm-gmail');
    ui.click('native-confirm','gmail'); await tick();
    expect(invoke).toHaveBeenCalledOnce(); expect(invoke.mock.calls[0][0]).toBe('revoke_google_grant');
    expect(invoke.mock.calls[0][1]!.input).toMatchObject({id:entry.id,generation:entry.generation});
    ui.controller.dispose();
  });

  it('keeps a timed-out native action fenced until its exact check settles', async () => {
    vi.useFakeTimers();
    const pending = deferred<unknown>(); let requestId = '';
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((command, args) => {
      if (command === 'configure_provider_connection') { requestId = (args!.input as {requestId:string}).requestId; return pending.promise; }
      if (command === 'read_provider_connection_action') return Promise.resolve({requestId, state:'settled', result:{requestId, outcome:'cancelled', connection:null}});
      throw new Error('unexpected');
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), nativeFor(invoke)),20); await tick(); await tick();
    ui.click('native-edit','api-key');
    const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
    field.value = 'synthetic-model'; field.dispatchEvent(new Event('input',{bubbles:true}));
    ui.click('native-submit','api-key'); await vi.advanceTimersByTimeAsync(21);
    expect(ui.host.textContent).toContain('not yet confirmed');
    ui.element('native-edit','gmail')?.click(); expect(invoke).toHaveBeenCalledTimes(1);
    ui.click('refresh'); await tick(); expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).toBe('true');
    ui.click('native-check'); await tick(); await tick();
    expect(invoke.mock.calls.filter(([name]) => name === 'configure_provider_connection')).toHaveLength(1);
    expect(ui.host.textContent).toContain('The key window was closed. OpenAI was not connected.');
    pending.resolve({requestId, outcome:'configured', connection:null}); await tick();
    expect(ui.host.textContent).not.toContain('Connection configured.');
    ui.controller.dispose(); vi.useRealTimers();
  });

  it('uses a reported local model only after explicit choice and dispatches a single configure', async () => {
    const pending = deferred<unknown>();
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((command) => command === 'list_provider_models'
      ? Promise.resolve({outcome:'available',models:[{id:'sample-model',label:'Sample model',source:'reported'}]}) : pending.promise);
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), nativeFor(invoke))); await tick(); await tick();
    ui.click('native-edit','local-model'); ui.click('native-models','local-model'); await tick(); await tick();
    const model = ui.host.querySelector<HTMLButtonElement>('[data-connection-action="native-use-model"]')!;
    expect(model.textContent).toContain('Sample model'); model.focus(); model.click();
    expect(ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')?.value).toBe('sample-model');
    ui.click('native-submit','local-model'); ui.element('native-submit','local-model')?.click();
    expect(invoke.mock.calls.filter(([name]) => name === 'configure_provider_connection')).toHaveLength(1);
    expect(invoke.mock.calls[1][1]!.input).toMatchObject({route:{kind:'local_server',port:11434,model:'sample-model'}});
    ui.controller.dispose();
  });

  it('keeps unknown and mismatched native checks blocked after leaving and returning', async () => {
    vi.useFakeTimers(); const pending = deferred<unknown>();
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name) => name === 'configure_provider_connection'
      ? pending.promise : Promise.resolve({requestId:'11111111-1111-4111-8111-111111111111',state:'settled',result:null}));
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), nativeFor(invoke)),20); await tick(); await tick();
    ui.click('native-edit','api-key'); const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
    field.value = 'synthetic-model'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','api-key');
    ui.controller.unmount(); ui.controller.mount(ui.host); await vi.advanceTimersByTimeAsync(21);
    ui.click('native-check'); await tick(); await tick();
    expect(ui.host.textContent).toContain('remains unconfirmed');
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).toBe('true');
    expect(invoke.mock.calls.filter(([name]) => name === 'configure_provider_connection')).toHaveLength(1);
    ui.controller.dispose(); vi.useRealTimers();
  });

  it('rejects invalid Gmail client IDs before invoking a native action', async () => {
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>();
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), nativeFor(invoke))); await tick(); await tick();
    ui.click('native-edit','gmail');
    const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="clientId"]')!;
    field.value = 'bad_id'; field.dispatchEvent(new Event('input',{bubbles:true}));
    ui.click('native-submit','gmail');
    expect(ui.host.textContent).toContain('ending in .apps.googleusercontent.com'); expect(invoke).not.toHaveBeenCalled();
    const invalid = ui.host.querySelector<HTMLInputElement>('[data-connection-field="clientId"]')!;
    expect(invalid.getAttribute('aria-invalid')).toBe('true'); expect(invalid.getAttribute('aria-describedby')).toBe('connection-client-error');
    expect(document.activeElement).toBe(invalid);
    ui.controller.dispose();
  });

  it.each([{model:'other',endpoint:'http://127.0.0.1:11434'}, {model:'expected',endpoint:'http://127.0.0.1:1234'}])('does not settle a configured result for a different model or destination', async ({model,endpoint}) => {
    vi.useFakeTimers();
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async (_name,args) => ({
      requestId:(args!.input as {requestId:string}).requestId, outcome:'configured', connection:{
        id:'11111111-1111-4111-8111-111111111111',generation:'22222222-2222-4222-8222-222222222222',kind:'localServer',state:'ready',model,endpoint,credentialPresent:null,accountLabel:null,
      },
    }));
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), nativeFor(invoke)),20); await tick(); await tick();
    ui.click('native-edit','local-model');
    const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
    field.value='expected'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','local-model');
    await tick(); await vi.advanceTimersByTimeAsync(21);
    expect(ui.host.textContent).toContain('not yet confirmed');
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).toBe('true');
    expect(ui.host.textContent).not.toContain('Connection configured.'); ui.controller.dispose(); vi.useRealTimers();
  });

  it('accepts the late reply to the same disconnect request without a separate check', async () => {
    vi.useFakeTimers(); const pending = deferred<unknown>(); let requestId = '';
    const entry = {id:'11111111-1111-4111-8111-111111111111',generation:'22222222-2222-4222-8222-222222222222',kind:'apiKey',state:'ready',model:'example',endpoint:null,credentialPresent:true,accountLabel:null};
    let rows = [entry];
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name,args) => {
      if (name === 'disconnect_provider_connection') { requestId = (args!.input as {requestId:string}).requestId; return pending.promise; }
      return Promise.resolve({requestId,state:'settled',result:{requestId,outcome:'disconnected',connection:null}});
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => rows),nativeFor(invoke)),20); await tick(); await tick();
    const disconnect = ui.host.querySelector<HTMLButtonElement>('[data-connection-action="native-disconnect"]')!;
    disconnect.focus(); disconnect.click(); ui.click('native-confirm','api-key'); await vi.advanceTimersByTimeAsync(21);
    expect(ui.host.textContent).toContain('not yet confirmed');
    rows = []; pending.resolve({requestId,outcome:'disconnected',connection:null}); await tick(); await tick();
    expect(ui.host.textContent).toContain('Connection disconnected on this device.');
    expect(ui.element('native-check')).toBeNull(); expect(ui.element('native-ack')).toBeNull();
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).not.toBe('true');
    expect(invoke.mock.calls.filter(([name]) => name === 'read_provider_connection_action')).toHaveLength(0);
    expect(invoke.mock.calls.filter(([name]) => name === 'disconnect_provider_connection')).toHaveLength(1);
    ui.controller.dispose(); vi.useRealTimers();
  });

  it('keeps the same check available after a settled result mismatches the requested action', async () => {
    vi.useFakeTimers(); const pending = deferred<unknown>(); let requestId = '';
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name,args) => {
      if (name === 'configure_provider_connection') { requestId = (args!.input as {requestId:string}).requestId; return pending.promise; }
      return Promise.resolve({requestId,state:'settled',result:{requestId,outcome:'connected',connection:{
        id:'11111111-1111-4111-8111-111111111111',generation:'22222222-2222-4222-8222-222222222222',kind:'gmailSend',state:'ready',model:null,endpoint:null,credentialPresent:true,accountLabel:'person@example.invalid',
      }}});
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []),nativeFor(invoke)),20); await tick(); await tick();
    ui.click('native-edit','api-key'); const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
    field.value='example'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','api-key');
    await vi.advanceTimersByTimeAsync(21); ui.click('native-check'); await tick(); await tick();
    expect(ui.host.textContent).toContain('did not match the request');
    expect(ui.element('native-check')?.getAttribute('aria-disabled')).not.toBe('true');
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).toBe('true');
    ui.click('native-check'); await tick(); await tick();
    expect(invoke.mock.calls.filter(([name]) => name === 'read_provider_connection_action')).toHaveLength(2);
    expect(invoke.mock.calls.filter(([name]) => name === 'configure_provider_connection')).toHaveLength(1);
    ui.controller.dispose(); vi.useRealTimers();
  });

  it('adopts the real marker after another window prevents admission, without acknowledging the wrong ID', async () => {
    const other = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'; let reads = 0;
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async (name,args) => {
      const requestId = (args!.input as {requestId:string|null}).requestId;
      if (name === 'read_provider_connection_action' && requestId === null) return ++reads === 1 ? {requestId:null,state:'none',result:null} : {requestId:other,state:'unknown',result:null};
      if (name === 'configure_provider_connection') return {requestId,outcome:'busy',connection:null};
      if (name === 'acknowledge_provider_connection_action') return {requestId:null,state:'none',result:null};
      throw new Error('unexpected');
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []),withCatalog(invoke))); await tick(); await tick();
    ui.click('native-edit','api-key'); const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
    field.value='example'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','api-key'); await tick(); await tick();
    expect(ui.host.textContent).toContain('previous connection action needs review');
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).toBe('true');
    expect(invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(0);
    ui.click('native-ack'); await tick(); await tick();
    const acknowledgements = invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action');
    expect(acknowledgements).toHaveLength(1); expect(acknowledgements[0][1]!.input).toEqual({requestId:other});
    expect(invoke.mock.calls.filter(([name]) => name === 'configure_provider_connection')).toHaveLength(1);
    ui.controller.dispose();
  });

  it('keeps a displayed settled outcome visible after its automatic exact acknowledgement', async () => {
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async (name,args) => {
      const requestId = (args!.input as {requestId:string|null}).requestId;
      if (name === 'read_provider_connection_action' || name === 'acknowledge_provider_connection_action') return {requestId:null,state:'none',result:null};
      return {requestId,outcome:'cancelled',connection:null};
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []),withCatalog(invoke))); await tick(); await tick();
    ui.click('native-edit','api-key'); const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
    field.value='example'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','api-key'); await tick(); await tick(); await tick();
    expect(ui.host.textContent).toContain('The key window was closed. OpenAI was not connected.');
    const action = invoke.mock.calls.find(([name]) => name === 'configure_provider_connection')!;
    const ack = invoke.mock.calls.find(([name]) => name === 'acknowledge_provider_connection_action')!;
    expect(ack[1]!.input).toEqual({requestId:(action[1]!.input as {requestId:string}).requestId});
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).not.toBe('true');
    ui.controller.unmount(); ui.controller.mount(ui.host); await tick(); await tick();
    expect(invoke.mock.calls.filter(([name,args]) => name === 'read_provider_connection_action' && (args!.input as {requestId:string|null}).requestId === null)).toHaveLength(2);
    ui.controller.dispose();
  });

  it('requires a fresh inventory and explicit acknowledgement of a cold unknown marker', async () => {
    const previous = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'; let reads = 0;
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async name => name === 'read_provider_connection_action'
      ? {requestId:previous,state:'unknown',result:null} : {requestId:null,state:'none',result:null});
    const reader = createConnectionStatusReader(async () => { if (++reads === 1) throw new Error('unavailable'); return []; });
    const ui = setup(createNativeConnectionSettingsService(reader,withCatalog(invoke))); await tick(); await tick();
    expect(ui.element('native-edit','gmail')).toBeNull();
    expect(ui.element('native-ack')).toBeNull();
    ui.click('refresh'); await tick(); await tick();
    expect(ui.element('native-ack')).not.toBeNull();
    expect(invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(0);
    ui.click('native-ack'); await tick(); await tick();
    expect(invoke.mock.calls.find(([name]) => name === 'acknowledge_provider_connection_action')?.[1]!.input).toEqual({requestId:previous});
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).not.toBe('true');
    expect(invoke.mock.calls.filter(([name]) => name === 'configure_provider_connection')).toHaveLength(0);
    ui.controller.dispose();
  });

  it('does not inspect inventory or enable changes while the initial marker read is pending', async () => {
    const marker = deferred<unknown>(); const list = vi.fn(async () => []);
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(() => marker.promise);
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(list),withCatalog(invoke))); await tick();
    expect(list).not.toHaveBeenCalled(); expect(ui.element('refresh')?.getAttribute('aria-disabled')).toBe('true');
    ui.element('refresh')?.click(); expect(list).not.toHaveBeenCalled();
    marker.resolve({requestId:null,state:'none',result:null}); await tick(); await tick();
    expect(list).toHaveBeenCalledOnce(); expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).not.toBe('true');
    ui.controller.dispose();
  });

  it('keeps changes fenced when acknowledging a recovered marker is unavailable', async () => {
    const previous = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async name => name === 'read_provider_connection_action'
      ? {requestId:previous,state:'unknown',result:null} : {requestId:previous,state:'unknown',result:null});
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []),withCatalog(invoke))); await tick(); await tick();
    ui.click('native-ack'); await tick(); await tick();
    expect(ui.host.textContent).toContain('review could not be confirmed');
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).toBe('true');
    expect(invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(1);
    expect(invoke.mock.calls.filter(([name]) => name === 'configure_provider_connection')).toHaveLength(0);
    ui.controller.dispose();
  });

  it('requires explicit review of unconfirmed Google revocation and preserves that result', async () => {
    const entry = {id:'11111111-1111-4111-8111-111111111111',generation:'22222222-2222-4222-8222-222222222222',kind:'gmailSend',state:'ready',model:null,endpoint:null,credentialPresent:true,accountLabel:'person@example.invalid'};
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async (name,args) => {
      if (name === 'read_provider_connection_action' || name === 'acknowledge_provider_connection_action') return {requestId:null,state:'none',result:null};
      return {requestId:(args!.input as {requestId:string}).requestId,outcome:'revocation_unconfirmed',connection:null};
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => [entry]),withCatalog(invoke))); await tick(); await tick();
    const revoke = ui.host.querySelector<HTMLButtonElement>('[data-connection-action="native-revoke"]')!; revoke.focus(); revoke.click();
    ui.click('native-confirm','gmail'); await tick(); await tick();
    expect(ui.host.textContent).toContain('Google revocation could not be confirmed.');
    expect(invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(0);
    ui.click('native-ack'); await tick();
    expect(ui.host.textContent).toContain('Google revocation could not be confirmed.');
    expect(invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(1);
    ui.controller.dispose();
  });

  it('recovers the other marker after a late busy reply to the same request', async () => {
    vi.useFakeTimers(); const pending = deferred<unknown>(); const other='aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'; let requestId='', latest=0;
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name,args) => {
      const id=(args!.input as {requestId:string|null}).requestId;
      if (name === 'configure_provider_connection') { requestId=id!; return pending.promise; }
      if (name === 'read_provider_connection_action' && id === null) return Promise.resolve(++latest === 1 ? {requestId:null,state:'none',result:null} : {requestId:other,state:'unknown',result:null});
      if (name === 'read_provider_connection_action') return Promise.resolve({requestId:id,state:'unknown',result:null});
      if (name === 'acknowledge_provider_connection_action') return Promise.resolve({requestId:null,state:'none',result:null});
      throw new Error('unexpected');
    });
    const ui=setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []),withCatalog(invoke)),20); await tick(); await tick();
    ui.click('native-edit','api-key'); const field=ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
    field.value='example'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','api-key');
    await vi.advanceTimersByTimeAsync(21); pending.resolve({requestId,outcome:'busy',connection:null}); await tick(); await tick(); await tick();
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).toBe('true');
    expect(ui.host.textContent).toContain('previous connection action needs review');
    expect(invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(0);
    ui.click('native-ack'); await tick();
    expect(invoke.mock.calls.find(([name]) => name === 'acknowledge_provider_connection_action')?.[1]!.input).toEqual({requestId:other});
    expect(invoke.mock.calls.filter(([name]) => name === 'configure_provider_connection')).toHaveLength(1);
    ui.controller.dispose(); vi.useRealTimers();
  });

  it('does not acknowledge a successful configuration while the fresh inventory disagrees', async () => {
    const entry = {id:'11111111-1111-4111-8111-111111111111',generation:'22222222-2222-4222-8222-222222222222',kind:'apiKey',state:'ready',model:'example',endpoint:null,credentialPresent:true,accountLabel:null};
    let rows: unknown[] = [];
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async (name,args) => {
      if (name === 'read_provider_connection_action' || name === 'acknowledge_provider_connection_action') return {requestId:null,state:'none',result:null};
      return {requestId:(args!.input as {requestId:string}).requestId,outcome:'configured',connection:entry};
    });
    const ui=setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => rows),withCatalog(invoke))); await tick(); await tick();
    ui.click('native-edit','api-key'); const field=ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
    field.value='example'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','api-key'); await tick(); await tick();
    expect(ui.host.textContent).toContain('Current connection status does not match');
    expect(ui.element('native-ack')).toBeNull();
    expect(invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(0);
    rows=[entry]; ui.click('refresh'); await tick(); await tick();
    expect(ui.element('native-ack')).not.toBeNull();
    ui.click('native-ack'); await tick();
    expect(invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(1);
    ui.controller.dispose();
  });

  it('requires explicit legacy preparation, then verifies the updated catalog before acknowledgement', async () => {
    let legacy = true; const old = {id:'11111111-1111-4111-8111-111111111111',generation:'22222222-2222-4222-8222-222222222222',kind:'localServer',state:'unavailable',model:'old-model',endpoint:'http://127.0.0.1:11434',credentialPresent:null,accountLabel:null};
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async (name,args) => {
      if (name === 'get_provider_catalog_state') return legacy ? 'legacyReconnectionRequired' : 'currentOrAbsent';
      if (name === 'read_provider_connection_action' || name === 'acknowledge_provider_connection_action') return {requestId:null,state:'none',result:null};
      if (name === 'prepare_provider_legacy_reconnection') { legacy = false; return {requestId:(args!.input as {requestId:string}).requestId,outcome:'prepared',connection:null}; }
      throw new Error('unexpected');
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => legacy ? [old] : []),createNativeConnectionActions(invoke))); await tick(); await tick();
    expect(ui.host.textContent).toContain('old connection records and vault entries will be kept');
    expect(ui.host.textContent).toContain('old-model'); expect(ui.element('native-edit','local-model')).toBeNull();
    expect(ui.host.querySelector('[data-connection-action="native-disconnect"]')).toBeNull();
    ui.click('legacy-review'); expect(invoke.mock.calls.filter(([name]) => name === 'prepare_provider_legacy_reconnection')).toHaveLength(0);
    ui.click('legacy-cancel'); expect(invoke.mock.calls.filter(([name]) => name === 'prepare_provider_legacy_reconnection')).toHaveLength(0);
    ui.click('legacy-review'); ui.click('legacy-confirm'); await tick(); await tick(); await tick();
    expect(ui.host.textContent).toContain('Older connections were disabled.');
    expect(invoke.mock.calls.filter(([name]) => name === 'prepare_provider_legacy_reconnection')).toHaveLength(1);
    expect(invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(1);
    expect(ui.element('native-edit','local-model')).not.toBeNull(); ui.controller.dispose();
  });

  it('withholds legacy preparation and acknowledgement when the inventory cannot be read', async () => {
    const prior='aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async name => name === 'get_provider_catalog_state' ? 'legacyReconnectionRequired' : {requestId:prior,state:'unknown',result:null});
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => { throw new Error('unavailable'); }),createNativeConnectionActions(invoke))); await tick(); await tick();
    expect(ui.host.textContent).toContain('Older connection status is unavailable');
    expect(ui.element('native-ack')).toBeNull(); expect(ui.element('legacy-review')?.getAttribute('aria-disabled')).toBe('true');
    expect(invoke.mock.calls.filter(([name]) => name === 'prepare_provider_legacy_reconnection' || name === 'acknowledge_provider_connection_action')).toHaveLength(0);
    ui.controller.dispose();
  });

  it('requires review of a readable legacy inventory before acknowledging a cold unknown marker', async () => {
    const prior='aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
    const old = {id:'11111111-1111-4111-8111-111111111111',generation:'22222222-2222-4222-8222-222222222222',kind:'localServer',state:'unavailable',model:'old-model',endpoint:'http://127.0.0.1:11434',credentialPresent:null,accountLabel:null};
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async name => {
      if (name === 'get_provider_catalog_state') return 'legacyReconnectionRequired';
      if (name === 'acknowledge_provider_connection_action') return {requestId:null,state:'none',result:null};
      return {requestId:prior,state:'unknown',result:null};
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => [old]),createNativeConnectionActions(invoke))); await tick(); await tick();
    expect(ui.host.textContent).toContain('old-model'); expect(ui.element('legacy-review')?.getAttribute('aria-disabled')).toBe('true');
    expect(ui.element('native-ack')).not.toBeNull();
    expect(invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(0);
    ui.click('native-ack'); await tick();
    expect(ui.element('legacy-review')?.getAttribute('aria-disabled')).not.toBe('true');
    expect(invoke.mock.calls.filter(([name]) => name === 'prepare_provider_legacy_reconnection')).toHaveLength(0);
    ui.controller.dispose();
  });
});

// The longest the native side can take after it sends the person to Google, read from its own limits.
function nativeSignInMs() {
  const source = (file: string) => readFileSync('src-tauri/crates/provider-connections/src/' + file, 'utf8');
  const consent = /const LIFETIME: Duration = Duration::from_secs\((\d+)\)/.exec(source('oauth.rs'));
  const reply = /\.timeout\(Duration::from_secs\((\d+)\)\)/.exec(source('gmail.rs'));
  // One token request and one identity request follow the consent.
  return (Number(consent![1]) + 2 * Number(reply![1])) * 1000;
}

const saved = (kind: 'gmailSend' | 'apiKey') => ({
  id:'11111111-1111-4111-8111-111111111111', generation:'22222222-2222-4222-8222-222222222222', kind, state:'unavailable',
  model: kind === 'apiKey' ? 'example' : null, endpoint:null, credentialPresent:null, accountLabel: kind === 'gmailSend' ? 'person@example.invalid' : null,
});

async function signingIn({clientSecret = false, unreadable = (): boolean => false} = {}) {
  vi.useFakeTimers();
  const pending = deferred<unknown>(); let requestId = ''; let rows: unknown[] = [];
  const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name, args) => {
    const id = (args!.input as {requestId:string|null}).requestId;
    if (name === 'connect_gmail_account') { requestId = id!; return pending.promise; }
    if (name === 'acknowledge_provider_connection_action') return Promise.resolve({requestId:null,state:'none',result:null});
    if (name === 'read_provider_connection_action' && id === null) return Promise.resolve(latest);
    if (name === 'read_provider_connection_action') return Promise.resolve(checked ?? {requestId: id, state:'waiting', result:null});
    throw new Error('unexpected');
  });
  let checked: unknown;
  let latest: unknown = {requestId:null,state:'none',result:null};
  const reader = createConnectionStatusReader(async () => { if (unreadable()) throw new Error('unavailable'); return rows; });
  const ui = setup(createNativeConnectionSettingsService(reader, withCatalog(invoke)), null);
  await tick(); await tick();
  ui.click('native-edit','gmail');
  const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="clientId"]')!;
  field.value = 'synthetic.apps.googleusercontent.com'; field.dispatchEvent(new Event('input',{bubbles:true}));
  // The box starts ticked.
  if (!clientSecret) ui.host.querySelector<HTMLInputElement>('[data-connection-field="nativeSecret"]')!.click();
  ui.click('native-submit','gmail');
  const calls = (name: string) => invoke.mock.calls.filter(([command]) => command === name).length;
  const answer = async (outcome: string, id = requestId) => {
    if (outcome === 'connected') rows = [saved('gmailSend')];
    pending.resolve({requestId:id, outcome, connection: outcome === 'connected' ? saved('gmailSend') : null});
    for (let i = 0; i < 4; i++) await tick();
  };
  // What the explicit check of the same request reports.
  const checkFinds = (outcome: string | null) => {
    if (outcome === 'connected') rows = [saved('gmailSend')];
    checked = outcome === null ? new Promise(() => {}) : Promise.resolve({requestId, state:'settled',
      result:{requestId, outcome, connection: outcome === 'connected' ? saved('gmailSend') : null}});
  };
  // The native side still holds the result, as before the review of it.
  const heldNatively = (outcome: string) => { latest = {requestId, state:'settled',
    result:{requestId, outcome, connection: outcome === 'connected' ? saved('gmailSend') : null}}; };
  const blocked = () => ui.element('native-edit','api-key')?.getAttribute('aria-disabled') === 'true';
  const focused = () => document.activeElement?.getAttribute('data-focus');
  // The page asks, shortly after it starts, whether Google's answer is awaited.
  const google = async () => { await vi.advanceTimersByTimeAsync(500); };
  return {...ui, google, calls, answer, checkFinds, heldNatively, blocked, focused, message: () => ui.host.querySelector('.feedback')?.textContent ?? ''};
}

function expectConnected(ui: Awaited<ReturnType<typeof signingIn>>) {
  expect(ui.message()).toBe('Gmail connection authorized.');
  expect(ui.element('native-check')).toBeNull(); expect(ui.element('native-ack')).toBeNull();
  expect(ui.blocked()).toBe(false);
  expect(ui.host.querySelector('[aria-labelledby="connection-gmail"] .connection-status')?.textContent).toBe('Status: Set up');
  expect(ui.host.textContent).not.toContain('Not confirmed');
  expect(ui.calls('connect_gmail_account')).toBe(1); expect(ui.calls('acknowledge_provider_connection_action')).toBe(1);
}

describe('signing in to Gmail', () => {
  afterEach(() => { vi.useRealTimers(); });

  it('says what to do in the browser and ends as connected when consent takes a minute', async () => {
    const ui = await signingIn();
    expect(ui.message()).toContain('Kareero then opens Google in your browser');
    await ui.google();
    expect(ui.message()).toContain('Finish in your browser');
    await vi.advanceTimersByTimeAsync(60_000);
    expect(ui.message()).toContain('Finish in your browser'); expect(ui.element('native-check')).toBeNull();
    await ui.answer('connected');
    expectConnected(ui); expect(ui.focused()).toBe('feedback');
    ui.controller.dispose();
  });

  it('waits at least as long as the native side can take', async () => {
    const ui = await signingIn();
    await vi.advanceTimersByTimeAsync(nativeSignInMs());
    expect(ui.element('native-check')).toBeNull();
    ui.controller.dispose();
  });

  it('offers a check when no reply comes, and accepts the reply to the same request afterwards', async () => {
    const ui = await signingIn();
    await vi.advanceTimersByTimeAsync(600_000);
    expect(ui.message()).toContain('not yet confirmed'); expect(ui.blocked()).toBe(true);
    ui.element('native-check')!.focus();
    await ui.answer('connected');
    expectConnected(ui); expect(ui.focused()).toBe('feedback');
    ui.controller.dispose();
  });

  it('refuses a reply that belongs to another request', async () => {
    const ui = await signingIn();
    await ui.answer('connected', 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa');
    expect(ui.message()).toContain('could not be confirmed'); expect(ui.host.textContent).not.toContain('authorized');
    expect(ui.blocked()).toBe(true); expect(ui.calls('acknowledge_provider_connection_action')).toBe(0);
    ui.controller.dispose();
  });

  it.each([
    ['cancelled', 'The sign-in was cancelled. Gmail was not connected.'],
    ['refused', 'Google did not give Kareero the permission, so Gmail was not connected.'],
    ['expired', 'The sign-in was not finished within 5 minutes. Gmail was not connected.'],
    ['unavailable', 'Gmail was not connected, and Kareero could not find out why.'],
  ])('says what happened and what to do when the sign-in is %s', async (outcome, text) => {
    const ui = await signingIn();
    await vi.advanceTimersByTimeAsync(60_000); await ui.answer(outcome);
    expect(ui.message()).toContain(text); expect(ui.host.textContent).not.toContain('authorized');
    expect(ui.message()).toMatch(outcome === 'unavailable' ? /Review the current connections/ : /[Cc]hoose Set up to try again\./);
    expect(ui.focused()).toBe('feedback');
    ui.controller.dispose();
  });

  it('shows the outcome on return when the reply came while the page was closed', async () => {
    const ui = await signingIn();
    ui.controller.unmount(); await vi.advanceTimersByTimeAsync(60_000); await ui.answer('connected');
    expect(ui.calls('acknowledge_provider_connection_action')).toBe(0);
    ui.controller.mount(ui.host); for (let i = 0; i < 4; i++) await tick();
    expectConnected(ui);
    ui.controller.dispose();
  });

  it('keeps waiting for the same sign-in after leaving and returning', async () => {
    const ui = await signingIn();
    await ui.google();
    ui.controller.unmount(); ui.controller.mount(ui.host); await tick();
    expect(ui.message()).toContain('Finish in your browser'); expect(ui.blocked()).toBe(true);
    await vi.advanceTimersByTimeAsync(60_000); await ui.answer('connected');
    expectConnected(ui);
    ui.controller.dispose();
  });

  it('waits as long for a key that the person is typing in the protected window', async () => {
    vi.useFakeTimers();
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(() => new Promise(() => {}));
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), nativeFor(invoke)), null); await tick(); await tick();
    ui.click('native-edit','api-key'); const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
    field.value = 'example'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','api-key');
    await vi.advanceTimersByTimeAsync(60_000);
    expect(ui.host.textContent).toContain('enter your key in the window Kareero opens'); expect(ui.element('native-check')).toBeNull();
    ui.controller.dispose();
  });

  it.each(['gmailSend', 'apiKey'] as const)('calls a saved %s connection set up, not unavailable or unconfirmed', async kind => {
    const service = createReadOnlyConnectionSettingsService(createConnectionStatusReader(async () => [saved(kind)]));
    const ui = setup(service); await tick();
    const card = ui.host.querySelector(`[aria-labelledby="connection-${kind === 'apiKey' ? 'api-key' : 'gmail'}"]`)!;
    expect(card.querySelector('.connection-status')?.textContent).toBe('Status: Set up');
    expect(card.querySelector('.connection-entry')?.textContent).toContain('Configured. Availability not checked');
    expect(card.textContent).not.toMatch(/Not confirmed|Unavailable/);
    ui.controller.dispose();
  });

  it('asks for a review of a result learned through the explicit check', async () => {
    const ui = await signingIn();
    await vi.advanceTimersByTimeAsync(600_000);
    ui.checkFinds('connected'); ui.click('native-check'); for (let i = 0; i < 4; i++) await tick();
    expect(ui.message()).toBe('Gmail connection authorized. Review the current connections before continuing.');
    expect(ui.calls('acknowledge_provider_connection_action')).toBe(0); expect(ui.element('native-ack')).not.toBeNull();
    ui.controller.dispose();
  });

  it('accepts the reply which arrives while a check of it is open', async () => {
    const ui = await signingIn();
    await vi.advanceTimersByTimeAsync(600_000);
    ui.checkFinds(null); ui.click('native-check'); await tick();
    await ui.answer('unavailable');
    const shown = ui.message();
    expect(shown).toContain('Gmail was not connected, and Kareero could not find out why.'); expect(ui.element('native-ack')).not.toBeNull();
    // The check which never answered changes nothing afterwards.
    await vi.advanceTimersByTimeAsync(60_000);
    expect(ui.message()).toBe(shown);
    ui.controller.dispose();
  });

  it('says first what happens first, and where to cancel while the secret is asked', async () => {
    const ui = await signingIn({clientSecret: true});
    ui.checkFinds(null);
    expect(ui.message()).toBe('If your computer asks you to unlock its password store, unlock it. Then enter the client secret in the window Kareero opens. To stop, cancel there.');
    expect(ui.element('native-stop')).toBeNull();
    ui.controller.dispose();
  });

  it('offers to stop only once the answer of Google is awaited', async () => {
    const ui = await signingIn({clientSecret: true});
    expect(ui.element('native-stop')).toBeNull();
    await ui.google();
    expect(ui.message()).toContain('Finish in your browser'); expect(ui.message()).not.toContain('window');
    expect(ui.element('native-stop')).not.toBeNull();
    ui.controller.dispose();
  });

  it('forgets the choices once the connection succeeds', async () => {
    const ui = await signingIn();
    await ui.answer('connected'); expectConnected(ui);
    ui.click('native-edit','gmail');
    expect(ui.host.querySelector<HTMLInputElement>('[data-connection-field="clientId"]')!.value).toBe('');
    expect(ui.host.querySelector<HTMLInputElement>('[data-connection-field="nativeSecret"]')!.checked).toBe(true);
    ui.controller.dispose();
  });

  it('gives a refusal one cause also when a client secret was entered', async () => {
    const ui = await signingIn({clientSecret: true});
    await ui.answer('refused');
    expect(ui.message()).toBe('Google did not give Kareero the permission, so Gmail was not connected. Choose Set up to try again.');
    ui.controller.dispose();
  });

  it('keeps a known result known when the inventory is read on a second try', async () => {
    let unreadable = false;
    const ui = await signingIn({unreadable: () => unreadable});
    unreadable = true; await ui.answer('connected');
    expect(ui.message()).toContain('connection status could not be refreshed');
    unreadable = false; ui.click('refresh'); for (let i = 0; i < 4; i++) await tick();
    expect(ui.message()).toBe('Gmail connection authorized. Review the current connections before continuing.');
    ui.click('native-ack'); for (let i = 0; i < 4; i++) await tick();
    expect(ui.blocked()).toBe(false);
    ui.controller.dispose();
  });

  it('announces only the sentence which is true for a result that needs no review', async () => {
    const ui = await signingIn(); ui.announce.mockClear();
    await ui.answer('connected');
    expect(ui.announce.mock.calls.flat()).toEqual(['Gmail connection authorized.']);
    ui.controller.dispose();
  });

  it('keeps and announces a known result when the previous action is checked', async () => {
    let unreadable = false;
    const ui = await signingIn({unreadable: () => unreadable});
    unreadable = true; await ui.answer('connected');
    ui.heldNatively('connected'); ui.announce.mockClear();
    ui.click('native-recover'); for (let i = 0; i < 4; i++) await tick();
    expect(ui.message()).toBe('Connection status is unavailable. Try again.');
    expect(ui.announce.mock.calls.flat()).toContain('Connection status is unavailable. Try again.');
    unreadable = false; ui.announce.mockClear();
    ui.click('native-recover'); for (let i = 0; i < 4; i++) await tick();
    const known = 'Gmail connection authorized. Review the current connections before continuing.';
    expect(ui.message()).toBe(known); expect(ui.announce.mock.calls.flat().at(-1)).toBe(known);
    ui.click('native-ack'); for (let i = 0; i < 4; i++) await tick();
    expect(ui.blocked()).toBe(false);
    ui.controller.dispose();
  });

  it('accepts the next action after a check overtook the review being saved', async () => {
    let release!: (value: unknown) => void; let acknowledgements = 0, reads = 0;
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name, args) => {
      if (name === 'acknowledge_provider_connection_action') return ++acknowledgements === 1
        ? new Promise(resolve => { release = resolve; }) : Promise.resolve({requestId:null,state:'none',result:null});
      if (name === 'read_provider_connection_action') { reads++; return Promise.resolve({requestId:null,state:'none',result:null}); }
      return Promise.resolve({requestId:(args!.input as {requestId:string}).requestId,outcome:'cancelled',connection:null});
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), withCatalog(invoke))); await tick(); await tick();
    const configure = async () => {
      ui.click('native-edit','api-key'); const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
      field.value = 'example'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','api-key');
      for (let i = 0; i < 4; i++) await tick();
    };
    await configure();
    ui.click('native-recover'); for (let i = 0; i < 4; i++) await tick();
    expect(reads).toBe(2);
    release({requestId:null,state:'none',result:null}); await tick();
    await configure();
    expect(acknowledgements).toBe(2);
    expect(ui.host.textContent).not.toContain('Saving review');
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).not.toBe('true');
    ui.controller.dispose();
  });

  it('offers the review again when an overtaken one ends after the next result', async () => {
    let release!: (value: unknown) => void; let acknowledgements = 0;
    const none = {requestId:null,state:'none',result:null};
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name, args) => {
      if (name === 'acknowledge_provider_connection_action') return ++acknowledgements === 1
        ? new Promise(resolve => { release = resolve; }) : Promise.resolve(none);
      if (name === 'read_provider_connection_action') return Promise.resolve(none);
      return Promise.resolve({requestId:(args!.input as {requestId:string}).requestId,outcome:'cancelled',connection:null});
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), withCatalog(invoke))); await tick(); await tick();
    const configure = async () => {
      ui.click('native-edit','api-key'); const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
      field.value = 'example'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','api-key');
      for (let i = 0; i < 4; i++) await tick();
    };
    await configure();
    ui.click('native-recover'); for (let i = 0; i < 4; i++) await tick();
    await configure();
    expect(ui.element('native-ack')?.textContent).toBe('Saving review…');
    release(none); for (let i = 0; i < 4; i++) await tick();
    expect(ui.element('native-ack')?.textContent).toBe('I reviewed the connections');
    ui.click('native-ack'); for (let i = 0; i < 4; i++) await tick();
    expect(ui.element('native-edit','api-key')?.getAttribute('aria-disabled')).not.toBe('true');
    ui.controller.dispose();
  });

  it('calls a connection set up once the current list is read after an older one', async () => {
    let legacy = true;
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async (name, args) => {
      if (name === 'get_provider_catalog_state') return legacy ? 'legacyReconnectionRequired' : 'currentOrAbsent';
      if (name === 'prepare_provider_legacy_reconnection') { legacy = false; return {requestId:(args!.input as {requestId:string}).requestId,outcome:'prepared',connection:null}; }
      return {requestId:null,state:'none',result:null};
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => [saved('gmailSend')]), createNativeConnectionActions(invoke))); await tick(); await tick();
    const status = () => ui.host.querySelector('[aria-labelledby="connection-gmail"] .connection-status')?.textContent;
    expect(status()).toBe('Status: Not confirmed');
    ui.click('legacy-review'); ui.click('legacy-confirm'); for (let i = 0; i < 6; i++) await tick();
    expect(status()).toBe('Status: Set up');
    ui.controller.dispose();
  });

  it('does not stay checking when the person returns during the check after a busy answer', async () => {
    const pending = deferred<unknown>(), stale = deferred<unknown>(); let requestId = '', reads = 0;
    const none = {requestId:null,state:'none',result:null};
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name, args) => {
      if (name === 'read_provider_connection_action') return ++reads === 2 ? stale.promise : Promise.resolve(none);
      requestId = (args!.input as {requestId:string}).requestId; return pending.promise;
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), withCatalog(invoke))); await tick(); await tick();
    ui.click('native-edit','api-key'); const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
    field.value = 'example'; field.dispatchEvent(new Event('input',{bubbles:true})); ui.click('native-submit','api-key');
    ui.controller.unmount(); pending.resolve({requestId,outcome:'busy',connection:null}); await tick();
    ui.controller.mount(ui.host); for (let i = 0; i < 4; i++) await tick();
    stale.resolve(none); for (let i = 0; i < 4; i++) await tick();
    expect(ui.host.textContent).not.toContain('Checking previous action');
    expect(ui.element('refresh')?.getAttribute('aria-disabled')).not.toBe('true');
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).not.toBe('true');
    ui.controller.dispose();
  });

  it('keeps the earlier words for connections in an older format', async () => {
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async name => name === 'get_provider_catalog_state'
      ? 'legacyReconnectionRequired' : {requestId:null,state:'none',result:null});
    const native = createNativeConnectionActions(invoke);
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => [saved('gmailSend'), {...saved('apiKey'), id:'33333333-3333-4333-8333-333333333333'}]), native));
    for (let i = 0; i < 4; i++) await tick();
    for (const kind of ['gmail', 'api-key']) {
      const card = ui.host.querySelector(`[aria-labelledby="connection-${kind}"]`)!;
      expect(card.querySelector('.connection-status')?.textContent).toBe('Status: Not confirmed');
      expect(card.querySelector('.connection-entry')?.textContent).toContain('Unavailable');
      expect(card.textContent).not.toMatch(/Set up$|Configured\. Availability/);
    }
    ui.controller.dispose();
  });
});

type Outcome = [outcome: string, sentence: string];
const both: Outcome[] = [
  ['store_missing', 'Kareero found no password store it can use'],
  ['store_locked', 'stayed locked or refused Kareero'],
  ['store_timeout', 'did not answer in time'],
  ['not_stored', 'could not confirm that your computer’s password store saved'],
  ['entry_unavailable', 'Kareero could not open its window'],
  ['unsupported', 'Kareero cannot make this connection on this computer'],
  ['left_in_store', 'It could not remove what it had just saved, or it kept it on purpose.'],
  ['unavailable', 'could not find out why'],
];
const apiKeyOutcomes: Outcome[] = [...both,
  ['cancelled', 'The key window was closed. OpenAI was not connected.'],
  ['secret_unusable', 'The key was empty, too long, or had a space'],
  ['refused', 'Kareero refused this setup, so OpenAI was not connected.'],
];
const gmailOutcomes: Outcome[] = [...both,
  ['cancelled', 'The sign-in was cancelled. Gmail was not connected.'],
  ['secret_unusable', 'The client secret was empty, too long, the client ID itself'],
  ['refused', 'Google did not give Kareero the permission'],
  ['expired', 'The sign-in was not finished within 5 minutes.'],
  ['no_browser', 'Kareero could not open your web browser'],
  ['client_refused', 'Google refused to finish the sign-in'],
  ['google_unreachable', 'Google could not be reached or could not finish the sign-in'],
];

/** A page whose native side holds each new connection until the test answers it. */
async function connecting({entry = () => windowEntry as unknown, stopped = (): unknown => true, latest = (): unknown => ({requestId:null,state:'none',result:null}), deadlineMs = null as number | null,
  checked = (requestId: string): unknown => ({requestId, state:'waiting', result:null}), rows = [] as unknown[]} = {}) {
  const sent: {command: string; input: Record<string, unknown>; answer: ReturnType<typeof deferred<unknown>>}[] = [];
  const stops: string[] = [];
  const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name, args) => {
    const input = args!.input as Record<string, unknown>;
    if (name === 'read_provider_connection_action') return Promise.resolve(input.requestId === null ? latest() : checked(input.requestId as string));
    if (name === 'acknowledge_provider_connection_action') return Promise.resolve({requestId:null,state:'none',result:null});
    if (name === 'stop_gmail_sign_in') {
      stops.push(input.requestId as string);
      const answer = stopped();
      return answer instanceof Promise ? answer : Promise.resolve({requestId: input.requestId, stopped: answer});
    }
    const answer = deferred<unknown>(); sent.push({command: name, input, answer}); return answer.promise;
  });
  const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => rows), withCatalog(invoke, entry)), deadlineMs);
  const settle = async () => { for (let i = 0; i < 4; i++) await tick(); };
  await settle();
  const field = (name: string) => ui.host.querySelector<HTMLInputElement>(`[data-connection-field="${name}"]`)!;
  const type = (name: string, value: string) => { field(name).value = value; field(name).dispatchEvent(new Event('input',{bubbles:true})); };
  const submit = (kind: 'api-key' | 'gmail') => {
    ui.click('native-edit', kind);
    if (kind === 'gmail') type('clientId', 'synthetic.apps.googleusercontent.com'); else type('model', 'synthetic-model');
    ui.click('native-submit', kind);
  };
  const answer = async (outcome: string) => {
    const last = sent.at(-1)!;
    last.answer.resolve({requestId: last.input.requestId, outcome, connection: null}); await settle();
  };
  const card = (kind: string) => ui.host.querySelector<HTMLElement>(`[aria-labelledby="connection-${kind}"]`)!;
  const message = () => ui.host.querySelector('.feedback p')?.textContent ?? '';
  const focused = () => document.activeElement?.getAttribute('data-focus');
  // With fake timers: the page asks, and finds that Google's answer is awaited.
  const google = async () => { await vi.advanceTimersByTimeAsync(500); await settle(); };
  return {...ui, google, invoke, sent, stops, settle, field, type, submit, answer, card, message, focused};
}

describe('a connection which was not made', () => {
  it.each(apiKeyOutcomes)('says why OpenAI was not connected after %s and lets the person retry', async (outcome, sentence) => {
    const ui = await connecting();
    ui.submit('api-key'); await ui.answer(outcome);
    expect(ui.message()).toContain(sentence); expect(ui.message()).toContain('OpenAI');
    expect(ui.message().includes('Review the current connections')).toBe(outcome === 'unavailable');
    expect(ui.focused()).toBe('feedback');
    if (outcome === 'unavailable') { ui.click('native-ack'); await ui.settle(); }
    ui.click('native-edit','api-key');
    expect(ui.field('model').value).toBe('synthetic-model');
    ui.click('native-submit','api-key');
    expect(ui.sent).toHaveLength(2);
    ui.controller.dispose();
  });

  it.each(gmailOutcomes)('says why Gmail was not connected after %s and lets the person retry', async (outcome, sentence) => {
    const ui = await connecting();
    ui.submit('gmail'); await ui.answer(outcome);
    expect(ui.message()).toContain(sentence); expect(ui.message()).toContain('Gmail');
    expect(ui.message().includes('Review the current connections')).toBe(outcome === 'unavailable');
    expect(ui.focused()).toBe('feedback'); expect(ui.element('native-stop')).toBeNull();
    if (outcome === 'unavailable') { ui.click('native-ack'); await ui.settle(); }
    ui.click('native-edit','gmail');
    expect(ui.field('clientId').value).toBe('synthetic.apps.googleusercontent.com');
    ui.click('native-submit','gmail');
    expect(ui.sent).toHaveLength(2);
    ui.controller.dispose();
  });

  it.each(['no_browser', 'client_refused', 'google_unreachable', 'expired'])('does not accept %s as the answer to a key', async outcome => {
    const ui = await connecting();
    ui.submit('api-key'); await ui.answer(outcome);
    expect(ui.message()).toBe('The action result did not match the request. Check the same action again.');
    ui.controller.dispose();
  });

  it('says to tick the box when Google refused a sign-in made without it', async () => {
    const ui = await connecting();
    ui.click('native-edit','gmail'); ui.field('nativeSecret').click(); ui.type('clientId', 'synthetic.apps.googleusercontent.com'); ui.click('native-submit','gmail');
    await ui.answer('client_refused');
    expect(ui.message()).toContain('You connected without a client secret. Choose Set up, tick the box for the client secret, and try again.');
    expect(ui.host.querySelector('.feedback code')).toBeNull();
    ui.controller.dispose();
  });

  it('shows the terminal command beside a refusal where the secret is entered there', async () => {
    const ui = await connecting({entry: () => ({nativeEntry: false, terminalEntry: true})});
    ui.submit('gmail'); await ui.answer('client_refused');
    expect(ui.message()).toContain('run the command below in Terminal'); expect(ui.message()).not.toContain('choose Set up');
    expect(ui.host.querySelector('.feedback code')?.textContent).toBe('~/Applications/Kareero.app/Contents/MacOS/kareero-connection-secret connect-gmail --client-id CLIENT_ID');
    ui.controller.dispose();
  });

  it('keeps the unticked box after a failure', async () => {
    const ui = await connecting();
    ui.click('native-edit','gmail');
    expect(ui.field('nativeSecret').checked).toBe(true);
    ui.field('nativeSecret').click(); ui.type('clientId', 'synthetic.apps.googleusercontent.com'); ui.click('native-submit','gmail');
    expect(ui.sent[0].input.useNativeClientSecret).toBe(false);
    await ui.answer('google_unreachable');
    ui.click('native-edit','gmail');
    expect(ui.field('nativeSecret').checked).toBe(false);
    ui.controller.dispose();
  });
});

describe('where a secret is entered', () => {
  const card = (entry: unknown) => connecting({entry: () => entry});

  it('explains the window and where the client ID comes from', async () => {
    const ui = await connecting();
    ui.click('native-edit','api-key');
    expect(ui.card('api-key').textContent).toContain('OpenAI bills use of the key to that project. Models: https://developers.openai.com/api/docs/models');
    expect(ui.card('api-key').textContent).toContain('Kareero asks for the key in a separate window, not on this page');
    ui.click('native-edit','gmail');
    expect(ui.card('gmail').querySelectorAll('.connection-steps li')).toHaveLength(4);
    expect(ui.card('gmail').textContent).toContain('https://console.developers.google.com/auth/clients');
    expect(ui.card('gmail').textContent).toContain('Google ends this permission after 7 days');
    expect(ui.field('nativeSecret').checked).toBe(true);
    expect(ui.host.querySelector('input[type="password"]')).toBeNull();
    ui.controller.dispose();
  });

  it('shows the terminal command in place of a window', async () => {
    const ui = await card({nativeEntry: false, terminalEntry: true});
    expect(ui.element('native-edit','api-key')).toBeNull();
    expect(ui.card('api-key').querySelector('code')?.textContent).toBe('~/Applications/Kareero.app/Contents/MacOS/kareero-connection-secret add-openai --model MODEL_ID');
    ui.click('native-edit','gmail');
    expect(ui.field('nativeSecret')).toBeNull();
    expect(ui.card('gmail').querySelector('code')?.textContent).toBe('~/Applications/Kareero.app/Contents/MacOS/kareero-connection-secret connect-gmail --client-id CLIENT_ID');
    ui.type('clientId', 'synthetic.apps.googleusercontent.com'); ui.click('native-submit','gmail');
    expect(ui.sent[0].input.useNativeClientSecret).toBe(false);
    expect(ui.message()).toContain('opens Google in your browser'); expect(ui.message()).not.toContain('window Kareero opens');
    ui.controller.dispose();
  });

  it.each([
    ['there is no protected way', {nativeEntry: false, terminalEntry: false}, 'Kareero has no protected way to enter a secret on this computer'],
    ['the answer cannot be read', {nativeEntry: 'yes', terminalEntry: false}, 'Kareero could not check how a secret is entered on this computer. Choose Refresh status.'],
  ])('offers no secret action when %s', async (_case, entry, sentence) => {
    const ui = await card(entry);
    for (const kind of ['api-key', 'gmail']) {
      expect(ui.element('native-edit', kind)).toBeNull();
      expect(ui.card(kind).textContent).toContain(sentence);
    }
    expect(ui.element('native-edit','local-model')).not.toBeNull();
    ui.controller.dispose();
  });

  it('asks again on refresh after an answer which could not be read', async () => {
    let entry: unknown = null;
    const ui = await connecting({entry: () => entry});
    entry = windowEntry; ui.click('refresh'); await ui.settle();
    expect(ui.element('native-edit','api-key')).not.toBeNull(); expect(ui.element('native-edit','gmail')).not.toBeNull();
    expect(ui.focused()).toBe('refresh');
    ui.controller.dispose();
  });
});

const running = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
const settled = (outcome: string, requestId = running) => ({requestId, state:'settled', result:{requestId, outcome, connection:null}});

describe('a removal which did not happen', () => {
  const disconnecting = async (action: 'native-disconnect' | 'native-revoke') => {
    const ui = await connecting({rows: [saved('gmailSend')]});
    ui.host.querySelector<HTMLButtonElement>(`[data-connection-action="${action}"]`)!.click();
    ui.click('native-confirm','gmail');
    return ui;
  };

  it.each([
    ['store_locked', 'password store is locked or refused Kareero, so nothing was removed'],
    ['store_timeout', 'did not answer in time, so nothing was removed'],
    ['store_missing', 'no password store it can use, so nothing was removed'],
  ])('keeps the connection and says so after %s', async (outcome, sentence) => {
    const ui = await disconnecting('native-disconnect');
    expect(ui.message()).toContain('If your computer asks you to unlock its password store, unlock it.');
    await ui.answer(outcome);
    expect(ui.message()).toContain(sentence); expect(ui.message()).toContain('still saved');
    expect(ui.message()).not.toContain('disconnected');
    expect(ui.element('native-ack')).toBeNull();
    expect(ui.host.querySelector('[data-connection-action="native-disconnect"]')?.getAttribute('aria-disabled')).toBeNull();
    ui.controller.dispose();
  });

  it('says that Google was not contacted when a revocation could not begin', async () => {
    const ui = await disconnecting('native-revoke');
    await ui.answer('store_locked');
    expect(ui.message()).toContain('nothing was removed, Google was not contacted');
    ui.controller.dispose();
  });

  it('keeps the connection, without a review, when a secret could not be removed', async () => {
    const ui = await disconnecting('native-disconnect');
    await ui.answer('left_in_store');
    expect(ui.message()).toBe('Kareero could not remove everything this connection keeps in your computer’s password store, so the connection is still saved. Unlock the store, then disconnect again.');
    expect(ui.element('native-ack')).toBeNull();
    expect(ui.host.querySelector('[data-connection-action="native-disconnect"]')?.getAttribute('aria-disabled')).toBeNull();
    ui.controller.dispose();
  });

  it.each([
    ['revoked_left_in_store', 'Google access was revoked', 'Your other connections use similar names, so keep their entries. Delete the unused ones there.'],
    ['revocation_unconfirmed_left_in_store', 'Google did not confirm the revocation, so remove Kareero’s access in your Google Account.', 'then choose Disconnect to try again.'],
  ])('says what Google confirmed and what may remain after %s, and asks for a review', async (outcome, confirmed, remains) => {
    const rows: unknown[] = [saved('gmailSend')];
    const ui = await connecting({rows});
    ui.host.querySelector<HTMLButtonElement>('[data-connection-action="native-revoke"]')!.click();
    ui.click('native-confirm','gmail');
    // A confirmed revocation takes the connection off the list; an unconfirmed one stays.
    if (outcome === 'revoked_left_in_store') rows.length = 0;
    else rows[0] = {...saved('gmailSend'), state:'revocationUnconfirmed'};
    await ui.answer(outcome);
    expect(ui.message()).toContain(confirmed); expect(ui.message()).toContain(remains);
    expect(ui.message()).toContain('Review the current connections before continuing.');
    ui.click('native-ack'); await ui.settle();
    expect(ui.message()).toContain('You can make another change.');
    ui.controller.dispose();
  });

  it('offers to disconnect a connection with an unconfirmed revocation, not to revoke it again', async () => {
    const ui = await connecting({rows: [{...saved('gmailSend'), state:'revocationUnconfirmed'}]});
    expect(ui.host.querySelector('[data-connection-action="native-disconnect"]')).not.toBeNull();
    expect(ui.host.querySelector('[data-connection-action="native-revoke"]')).toBeNull();
    ui.controller.dispose();
  });

  it('says what may remain when the page did not start the revocation', async () => {
    const ui = await connecting({latest: () => settled('revoked_left_in_store')});
    expect(ui.message()).toContain('Google access was revoked');
    expect(ui.message()).toContain('Entries may remain');
    ui.controller.dispose();
  });
});

describe('how a secret is entered, when that never answers', () => {
  afterEach(() => { vi.useRealTimers(); });

  it('still shows the saved connections and offers to disconnect them', async () => {
    vi.useFakeTimers();
    const ui = await connecting({entry: () => new Promise(() => {}), rows: [saved('gmailSend')]});
    await vi.advanceTimersByTimeAsync(5_000); await ui.settle();
    expect(ui.card('gmail').textContent).toContain('person@example.invalid');
    expect(ui.host.querySelector('[data-connection-action="native-disconnect"]')?.getAttribute('aria-disabled')).toBeNull();
    expect(ui.message()).toBe('Connection status updated.');
    expect(ui.card('gmail').textContent).toContain('could not check how a secret is entered');
    ui.controller.dispose();
  });
});

describe('stopping a sign-in', () => {
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.useRealTimers(); });

  it('stops the same request and accepts Set up again at once', async () => {
    const ui = await connecting();
    ui.submit('gmail'); await ui.google();
    expect(ui.message()).toContain('choose Stop sign-in');
    ui.click('native-stop'); ui.element('native-stop')?.click(); await ui.settle();
    expect(ui.stops).toEqual([ui.sent[0].input.requestId]);
    expect(ui.message()).toBe('Stopping the sign-in…');
    expect(ui.element('native-stop')?.getAttribute('aria-disabled')).toBe('true'); expect(ui.focused()).toBe('feedback');
    await ui.answer('cancelled');
    expect(ui.message()).toBe('The sign-in was cancelled. Gmail was not connected. Choose Set up to try again.');
    expect(ui.element('native-stop')).toBeNull(); expect(ui.focused()).toBe('feedback');
    ui.click('native-edit','gmail'); ui.click('native-submit','gmail'); await ui.google();
    expect(ui.sent).toHaveLength(2); expect(ui.element('native-stop')?.getAttribute('aria-disabled')).toBeNull();
    ui.controller.dispose();
  });

  it.each([
    ['there is no wait for Google', false, 'There is no sign-in here that can be stopped.'],
    ['the reply cannot be read', 'no', 'Kareero could not confirm that the sign-in was stopped. Choose Stop sign-in again.'],
  ])('says so when %s and keeps waiting', async (_case, stopped, sentence) => {
    const ui = await connecting({stopped: () => stopped});
    ui.submit('gmail'); await ui.google(); ui.click('native-stop'); await ui.settle();
    expect(ui.message()).toContain(sentence);
    expect(ui.element('native-stop')?.getAttribute('aria-disabled')).toBeNull(); expect(ui.focused()).toBe('feedback');
    await ui.answer('refused');
    expect(ui.message()).toContain('Google did not give Kareero the permission');
    ui.controller.dispose();
  });

  it('keeps the result of a sign-in which ended before the stop was answered', async () => {
    const reply = deferred<unknown>();
    const ui = await connecting({stopped: () => reply.promise});
    ui.submit('gmail'); await ui.google(); ui.click('native-stop'); await ui.answer('expired');
    reply.resolve({requestId: ui.sent[0].input.requestId, stopped: false}); await ui.settle();
    expect(ui.message()).toContain('The sign-in was not finished within');
    ui.controller.dispose();
  });

  it('offers no stop once Google has answered, and says what may be waiting', async () => {
    let state = 'waiting';
    const ui = await connecting({checked: () => ({requestId: ui.sent[0].input.requestId, state, result:null})});
    ui.submit('gmail'); await ui.google();
    expect(ui.element('native-stop')).not.toBeNull();
    state = 'pending'; await ui.google();
    expect(ui.message()).toBe('Kareero is no longer waiting for your browser and is finishing the sign-in. If your computer asks you to unlock its password store, unlock it.');
    expect(ui.element('native-stop')).toBeNull();
    await ui.answer('not_stored');
    expect(ui.message()).toContain('could not confirm');
    ui.controller.dispose();
  });

  it('offers no stop while a key is typed', async () => {
    const ui = await connecting();
    ui.submit('api-key'); await ui.google();
    expect(ui.element('native-stop')).toBeNull();
    ui.controller.dispose();
  });

  it('offers to stop a sign-in which is still waiting when the page opens, and shows how it ended', async () => {
    let now: unknown = {requestId: running, state:'waiting', result:null};
    const ui = await connecting({latest: () => now});
    expect(ui.message()).toContain('It is a sign-in which waits for Google: finish it in your browser, or choose Stop sign-in.');
    ui.click('native-stop'); await ui.settle();
    expect(ui.stops).toEqual([running]);
    expect(ui.message()).toBe('The sign-in is stopping. Choose Check previous action to see how it ended.');
    now = settled('cancelled'); ui.announce.mockClear();
    ui.click('native-recover'); await ui.settle();
    const ended = 'The sign-in was cancelled. Gmail was not connected. Choose Set up to try again. Review the current connections before continuing.';
    expect(ui.message()).toBe(ended); expect(ui.announce.mock.calls.flat().at(-1)).toBe(ended);
    expect(ui.element('native-stop')).toBeNull();
    ui.click('native-ack'); await ui.settle();
    expect(ui.message()).toBe('The sign-in was cancelled. Gmail was not connected. Choose Set up to try again. You can make another change.');
    expect(ui.element('native-edit','gmail')?.getAttribute('aria-disabled')).toBeNull();
    ui.controller.dispose();
  });

  it('shows the result of an action which ended without ever being recorded', async () => {
    let now: unknown = {requestId: running, state:'pending', result:null};
    const ui = await connecting({latest: () => now, checked: () => settled('cancelled')});
    expect(ui.message()).toContain('If a Kareero window or a terminal is waiting for you, finish or cancel there.');
    expect(ui.element('native-stop')).toBeNull();
    now = {requestId:null, state:'none', result:null};
    ui.click('native-recover'); await ui.settle();
    expect(ui.message()).toBe('The previous connection action was cancelled. Review the current connections before continuing.');
    ui.controller.dispose();
  });

  it('shows a settled result which is there when the page opens', async () => {
    const ui = await connecting({latest: () => settled('google_unreachable')});
    expect(ui.message()).toContain('Google could not be reached or could not finish the sign-in just now.');
    ui.controller.dispose();
  });
});

it('states the same minutes for consent as the native side allows', async () => {
  const lifetime = /const LIFETIME: Duration = Duration::from_secs\((\d+)\)/.exec(readFileSync('src-tauri/crates/provider-connections/src/oauth.rs', 'utf8'));
  vi.useFakeTimers();
  const ui = await connecting();
  ui.submit('gmail'); await ui.google();
  expect(ui.message()).toContain(`within ${Number(lifetime![1]) / 60} minutes.`);
  ui.controller.dispose(); vi.useRealTimers();
});

describe('a change which could not be recorded', () => {
  const sentence = 'Kareero could not use its own record of connection changes, so it did not make this change.';
  const localModel = {...saved('apiKey'), kind:'localServer', state:'ready', endpoint:'http://127.0.0.1:11434'};
  const changes: [change: string, rows: unknown[], start: (ui: Awaited<ReturnType<typeof connecting>>) => void, next: string][] = [
    ['a local model', [], ui => { ui.click('native-edit','local-model'); ui.type('model', 'synthetic-model'); ui.click('native-submit','local-model'); }, '[data-connection-action="native-edit"][data-kind="local-model"]'],
    ['a Copilot model', [], ui => { ui.click('native-edit','provider-account'); ui.type('model', 'synthetic-model'); ui.click('native-submit','provider-account'); }, '[data-connection-action="native-edit"][data-kind="provider-account"]'],
    ['a key', [], ui => ui.submit('api-key'), '[data-connection-action="native-edit"][data-kind="api-key"]'],
    ['a Gmail sign-in', [], ui => ui.submit('gmail'), '[data-connection-action="native-edit"][data-kind="gmail"]'],
    ['a disconnection', [localModel], ui => { ui.host.querySelector<HTMLButtonElement>('[data-connection-action="native-disconnect"]')!.click(); ui.click('native-confirm','local-model'); }, '[data-connection-action="native-disconnect"]'],
    ['a revocation', [saved('gmailSend')], ui => { ui.host.querySelector<HTMLButtonElement>('[data-connection-action="native-revoke"]')!.click(); ui.click('native-confirm','gmail'); }, '[data-connection-action="native-revoke"]'],
  ];

  it.each(changes)('says that %s was not made and accepts the next change at once', async (_change, rows, start, next) => {
    const ui = await connecting({rows});
    start(ui); await ui.answer('not_started');
    expect(ui.message()).toContain(sentence);
    expect(ui.message()).toContain('then try again');
    expect(ui.element('native-check')).toBeNull(); expect(ui.element('native-ack')).toBeNull();
    expect(ui.invoke.mock.calls.filter(([name]) => name === 'acknowledge_provider_connection_action')).toHaveLength(1);
    expect(ui.host.querySelector(next)?.getAttribute('aria-disabled')).toBeNull();
    expect(ui.focused()).toBe('feedback');
    ui.controller.dispose();
  });

  it('says the same of older connections which were not prepared', async () => {
    let sent = '';
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name, args) => {
      if (name === 'get_provider_catalog_state') return Promise.resolve('legacyReconnectionRequired');
      if (name === 'get_secret_entry') return Promise.resolve(windowEntry);
      if (name === 'acknowledge_provider_connection_action') return Promise.resolve({requestId:null,state:'none',result:null});
      if (name === 'read_provider_connection_action') return Promise.resolve({requestId:null,state:'none',result:null});
      sent = (args!.input as {requestId:string}).requestId;
      return Promise.resolve({requestId: sent, outcome:'not_started', connection:null});
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), createNativeConnectionActions(invoke))); await tick(); await tick();
    ui.click('legacy-review'); ui.click('legacy-confirm'); for (let i = 0; i < 4; i++) await tick();
    expect(ui.host.textContent).toContain(sentence);
    expect(ui.element('native-check')).toBeNull(); expect(ui.element('native-ack')).toBeNull();
    expect(ui.element('legacy-review')?.getAttribute('aria-disabled')).toBeNull();
    ui.controller.dispose();
  });

  it('does not settle older connections which are still read as older after they were prepared', async () => {
    let older = true, sent = '';
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name, args) => {
      if (name === 'get_provider_catalog_state') return Promise.resolve(older ? 'legacyReconnectionRequired' : 'currentOrAbsent');
      if (name === 'get_secret_entry') return Promise.resolve(windowEntry);
      if (name === 'acknowledge_provider_connection_action') return Promise.resolve({requestId:null,state:'none',result:null});
      if (name === 'read_provider_connection_action') return Promise.resolve({requestId:null,state:'none',result:null});
      sent = (args!.input as {requestId:string}).requestId;
      return Promise.resolve({requestId: sent, outcome:'prepared', connection:null});
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), createNativeConnectionActions(invoke)));
    const settle = async () => { for (let i = 0; i < 4; i++) await tick(); };
    const message = () => ui.host.querySelector('.feedback p')?.textContent ?? '';
    await settle();
    ui.click('legacy-review'); ui.click('legacy-confirm'); await settle();
    const mismatch = 'Current connection status does not match the action result. Refresh it before continuing.';
    expect(message()).toBe(mismatch);
    ui.click('refresh'); await settle();
    expect(message()).toBe(mismatch);
    expect(ui.element('native-ack')).toBeNull();
    older = false; ui.click('refresh'); await settle();
    expect(message()).toContain('Older connections were disabled.');
    ui.click('native-ack'); await settle();
    expect(message()).toContain('You can make another change.');
    ui.controller.dispose();
  });

  it.each([['a revocation', 'native-revoke', 'revoked', 'Google access revoked'], ['older connections', 'legacy', 'prepared', 'Older connections were disabled.']])(
    'does not show the result of %s beside a list which disagrees, once its record is gone', async (_change, action, outcome, sentence) => {
    let sent = '';
    const row = saved('gmailSend');
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name, args) => {
      if (name === 'get_provider_catalog_state') return Promise.resolve(action === 'legacy' ? 'legacyReconnectionRequired' : 'currentOrAbsent');
      if (name === 'get_secret_entry') return Promise.resolve(windowEntry);
      if (name === 'acknowledge_provider_connection_action' || name === 'read_provider_connection_action') return Promise.resolve({requestId:null,state:'none',result:null});
      sent = (args!.input as {requestId:string}).requestId;
      return Promise.resolve({requestId: sent, outcome, connection:null});
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => action === 'legacy' ? [] : [row]), createNativeConnectionActions(invoke)));
    const settle = async () => { for (let i = 0; i < 4; i++) await tick(); };
    const message = () => ui.host.querySelector('.feedback p')?.textContent ?? '';
    await settle();
    if (action === 'legacy') { ui.click('legacy-review'); ui.click('legacy-confirm'); }
    else { ui.host.querySelector<HTMLButtonElement>('[data-connection-action="native-revoke"]')!.click(); ui.click('native-confirm','gmail'); }
    await settle();
    const mismatch = 'Current connection status does not match the action result. Refresh it before continuing.';
    expect(message()).toBe(mismatch);
    ui.click('native-recover'); await settle();
    expect(message()).toBe(mismatch);
    expect(message()).not.toContain(sentence);
    expect(ui.announce.mock.calls.flat().at(-1)).toBe(mismatch);
    // Nothing is left to settle, so the page does not stay closed.
    expect(ui.element('native-recover')).toBeNull();
    expect(ui.element('refresh')?.getAttribute('aria-disabled')).toBeNull();
    ui.controller.dispose();
  });

  it('says it of a change which the page did not start', async () => {
    const ui = await connecting({latest: () => settled('not_started')});
    expect(ui.message()).toContain(sentence);
    ui.click('native-ack'); await ui.settle();
    expect(ui.element('native-edit','api-key')?.getAttribute('aria-disabled')).toBeNull();
    ui.controller.dispose();
  });

  it('keeps saying it of older connections whose review could not be saved', async () => {
    let sent = '', acknowledged = false;
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name, args) => {
      const input = args?.input as {requestId:string|null};
      if (name === 'get_provider_catalog_state') return Promise.resolve('legacyReconnectionRequired');
      if (name === 'get_secret_entry') return Promise.resolve(windowEntry);
      const result = () => ({requestId: sent, outcome:'not_started', connection:null});
      // The first clearing of the marker fails.
      if (name === 'acknowledge_provider_connection_action') { const cleared = acknowledged; acknowledged = true; return Promise.resolve(cleared ? {requestId:null,state:'none',result:null} : {requestId:sent,state:'unknown',result:null}); }
      if (name === 'read_provider_connection_action') return Promise.resolve(sent ? {requestId:sent,state:'settled',result: result()} : {requestId:null,state:'none',result:null});
      sent = input.requestId!;
      return Promise.resolve(result());
    });
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), createNativeConnectionActions(invoke)));
    const settle = async () => { for (let i = 0; i < 4; i++) await tick(); };
    const message = () => ui.host.querySelector('.feedback p')?.textContent ?? '';
    await settle();
    ui.click('legacy-review'); ui.click('legacy-confirm'); await settle();
    expect(message()).toContain('The review could not be confirmed.');
    ui.click('native-recover'); await settle();
    expect(message()).toContain(sentence);
    ui.click('native-ack'); await settle();
    expect(message()).toContain(sentence); expect(message()).toContain('You can make another change.');
    ui.controller.dispose();
  });
});

describe('a secret which may remain beside a list which cannot be read', () => {
  const remains = 'An entry may remain in your computer’s password store, under a name containing com.ejupilabs.kareero.connections';
  const causes = 'Kareero could not remove it, or kept it on purpose.';
  /** A page whose list stops being readable while the change runs. */
  const unreadable = async (latest?: () => unknown, recordBroken = () => false) => {
    let broken = !!latest; let sent = '';
    const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>((name, args) => {
      const input = args!.input as {requestId:string|null};
      if (name === 'read_provider_connection_action') return recordBroken() ? Promise.reject(new Error('unavailable'))
        : Promise.resolve(latest?.() ?? {requestId:null,state:'none',result:null});
      if (name === 'acknowledge_provider_connection_action') return Promise.resolve({requestId:null,state:'none',result:null});
      sent = input.requestId!; broken = true;
      return pending.promise;
    });
    const pending = deferred<unknown>();
    const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => { if (broken) throw new Error('unavailable'); return []; }), withCatalog(invoke)));
    const settle = async () => { for (let i = 0; i < 4; i++) await tick(); };
    await settle();
    const answer = async (outcome: string) => {
      ui.click('native-edit','api-key');
      const field = ui.host.querySelector<HTMLInputElement>('[data-connection-field="model"]')!;
      field.value = 'synthetic-model'; field.dispatchEvent(new Event('input',{bubbles:true}));
      ui.click('native-submit','api-key');
      pending.resolve({requestId:sent, outcome, connection:null}); await settle();
    };
    const message = () => ui.host.querySelector('.feedback p')?.textContent ?? '';
    return {...ui, settle, answer, message, readable: () => { broken = false; }};
  };

  it('names the password store with the result, after a refresh, and until the list is read', async () => {
    const ui = await unreadable();
    await ui.answer('left_in_store');
    expect(ui.message()).toContain(remains); expect(ui.message()).toContain(causes);
    expect(ui.message()).toContain('Delete nothing there until the connections are shown again.');
    expect(ui.announce.mock.calls.flat().at(-1)).toBe(ui.message());
    ui.click('refresh'); await ui.settle();
    expect(ui.message()).toContain('Connection status is unavailable.'); expect(ui.message()).toContain(remains);
    ui.readable(); ui.click('refresh'); await ui.settle();
    expect(ui.message()).toContain('could not confirm that OpenAI was connected');
    ui.click('native-ack'); await ui.settle();
    expect(ui.element('native-edit','api-key')?.getAttribute('aria-disabled')).toBeNull();
    ui.controller.dispose();
  });

  it('names it when the page did not start the change', async () => {
    const ui = await unreadable(() => settled('left_in_store'));
    expect(ui.message()).toContain(remains); expect(ui.message()).toContain(causes);
    ui.controller.dispose();
  });

  it('adds that Google did not confirm a revocation', async () => {
    const ui = await unreadable(() => settled('revocation_unconfirmed_left_in_store'));
    expect(ui.message()).toContain(remains);
    expect(ui.message()).toContain('Google did not confirm the revocation, so remove Kareero’s access in your Google Account.');
    ui.controller.dispose();
  });

  it('says that a change was not made, with the result and after a refresh', async () => {
    const ui = await unreadable();
    await ui.answer('not_started');
    const sentence = 'Kareero could not use its own record of connection changes, so it did not make this change.';
    expect(ui.message()).toContain(sentence);
    ui.click('refresh'); await ui.settle();
    expect(ui.message()).toContain('Connection status is unavailable.'); expect(ui.message()).toContain(sentence);
    ui.controller.dispose();
  });

  it('keeps saying that a change was not made after Check previous action, until the list is read', async () => {
    const ui = await unreadable();
    await ui.answer('not_started');
    const sentence = 'Kareero could not use its own record of connection changes, so it did not make this change.';
    ui.click('native-recover'); await ui.settle();
    expect(ui.message()).toContain('Connection status is unavailable.'); expect(ui.message()).toContain(sentence);
    expect(ui.announce.mock.calls.flat().at(-1)).toBe(ui.message());
    ui.readable(); ui.click('native-recover'); await ui.settle();
    expect(ui.message()).toContain(sentence); expect(ui.announce.mock.calls.flat().at(-1)).toBe(ui.message());
    expect(ui.element('native-recover')).toBeNull(); expect(ui.element('native-ack')).toBeNull();
    expect(ui.element('native-edit','api-key')?.getAttribute('aria-disabled')).toBeNull();
    // Once shown beside the list, it is not said again.
    ui.click('refresh'); await ui.settle();
    expect(ui.message()).toBe('Connection status updated.');
    ui.controller.dispose();
  });

  it('keeps saying that a change was not made while the record of changes cannot be read either', async () => {
    let recordBroken = false;
    const ui = await unreadable(undefined, () => recordBroken);
    await ui.answer('not_started');
    const sentence = 'Kareero could not use its own record of connection changes, so it did not make this change.';
    recordBroken = true; ui.click('native-recover'); await ui.settle();
    expect(ui.message()).toContain('Could not check the previous connection action.');
    expect(ui.message()).toContain(sentence);
    expect(ui.announce.mock.calls.flat().at(-1)).toBe(ui.message());
    expect(ui.element('native-recover')).not.toBeNull();
    ui.controller.dispose();
  });

  it('says that Google did not confirm a revocation which left nothing', async () => {
    const ui = await unreadable(() => settled('revocation_unconfirmed'));
    expect(ui.message()).toContain('Google did not confirm the revocation, so remove Kareero’s access in your Google Account.');
    expect(ui.message()).not.toContain('may remain');
    ui.controller.dispose();
  });

  it('says nothing of it for a result which left nothing', async () => {
    const ui = await unreadable();
    await ui.answer('store_locked');
    expect(ui.message()).not.toContain('may remain');
    ui.controller.dispose();
  });
});

it('says that an entry may remain, and where, after a connection was stopped', async () => {
  let remains = true;
  const invoke = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(name => Promise.resolve(
    {requestId:null,state:'none',result:null}));
  const ui = setup(createNativeConnectionSettingsService(createConnectionStatusReader(async () => []), withCatalog(invoke, undefined, () => remains)));
  const settle = async () => { for (let i = 0; i < 4; i++) await tick(); };
  await settle();
  const note = 'An unused entry may remain in your computer’s password store, under a name containing com.ejupilabs.kareero.connections.';
  expect(ui.host.textContent).toContain(note);
  expect(ui.announce.mock.calls.flat().join()).toContain(note);
  // The next refresh, once the entry is gone.
  remains = false;
  ui.click('refresh'); await settle();
  expect(ui.host.textContent).not.toContain(note);
  expect(ui.host.contains(document.activeElement)).toBe(true);
  ui.controller.dispose();
});
