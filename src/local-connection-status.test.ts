import { afterEach, describe, expect, it, vi } from 'vitest';
import { connectionStateLabel, createConnectionStatusReader, createNativeConnectionStatusReader } from './local-connection-status';

const id = '11111111-1111-4111-8111-111111111111';
const revision = '22222222-2222-4222-8222-222222222222';
const local = () => ({id, generation: revision, kind: 'localServer', state: 'ready', model: 'example-model', endpoint: 'http://127.0.0.1:1234', credentialPresent: null, accountLabel: null});
const gmail = () => ({id: '33333333-3333-4333-8333-333333333333', generation: revision, kind: 'gmailSend', state: 'unavailable', model: null, endpoint: null, credentialPresent: null, accountLabel: 'person@example.invalid'});
afterEach(() => vi.useRealTimers());

describe('read-only connection status adapter', () => {
  it('uses the exact registered read-only command with no arguments', async () => {
    const invoke = vi.fn(async (_command: string) => [local()]);
    expect(await createNativeConnectionStatusReader(invoke).read()).toEqual({ok:true, connections:[local()]});
    expect(invoke).toHaveBeenCalledExactlyOnceWith('list_provider_connections');
  });
  it('returns multiple exact public identities without claiming availability', async () => {
    const source = [local(), gmail()];
    const list = vi.fn(async () => source); const reader = createConnectionStatusReader(list);
    const result = await reader.read();
    expect(list).toHaveBeenCalledOnce(); expect(result).toEqual({ok:true, connections: source});
    expect(connectionStateLabel('ready')).toBe('Configured. Availability not checked');
    source[0].model = 'changed-after-read';
    expect(result.ok && result.connections[0].model).toBe('example-model');
  });

  it('accepts verified absence without performing an action', async () => {
    const list = vi.fn(async () => []); expect(await createConnectionStatusReader(list).read()).toEqual({ok:true, connections:[]});
    expect(list).toHaveBeenCalledOnce();
  });

  it('keeps API-key and provider-account routes separate without exposing credentials', async () => {
    const api = {...local(), kind:'apiKey', state:'unavailable', endpoint:null};
    const cli = {...local(), id:'44444444-4444-4444-8444-444444444444', kind:'officialCli', state:'unsupported', endpoint:null};
    const result = await createConnectionStatusReader(async () => [api, cli]).read();
    expect(result).toEqual({ok:true, connections:[api, cli]});
    expect(result.ok && result.connections.map(row => row.credentialPresent)).toEqual([null, null]);
  });

  it('accepts the official Copilot public projection without an executable destination', async () => {
    const cli = {id:'44444444-4444-4444-8444-444444444444',generation:'55555555-5555-4555-8555-555555555555',kind:'officialCli',state:'authorizationRequired',model:'synthetic-subscription-model',endpoint:null,credentialPresent:null,accountLabel:null};
    expect(await createConnectionStatusReader(async () => [local(), gmail(), cli]).read()).toEqual({ok:true,connections:[local(),gmail(),cli]});
    expect(await createConnectionStatusReader(async () => [{...cli,endpoint:'GitHub Copilot at github.com'}]).read()).toEqual({ok:false,reason:'unavailable'});
  });

  it('rejects duplicate identity, malformed revisions, unknown fields and unsafe destinations', async () => {
    const invalid = [
      [local(), local()], [{...local(), generation:'bad'}], [{...local(), extra:'unexpected'}],
      [{...local(), endpoint:'https://remote.example.invalid:1234'}], [{...local(), endpoint:'http://127.0.0.1:65536'}],
      [{...local(), endpoint:'http://127.0.0.1:1234/?token=synthetic'}], [{...local(), state:'connected'}],
      [{...gmail(), accountLabel:'private..name@example.invalid'}],
      [{...local(), model:'sk-123456789012345678901234567890'}],
      Array.from({length: 65}, () => local()),
    ];
    for (const value of invalid) expect(await createConnectionStatusReader(async () => value).read()).toEqual({ok:false, reason:'unavailable'});
  });

  it('does not expose native error strings or extra credential fields', async () => {
    const secret = 'SYNTHETIC_SECRET_MUST_NOT_APPEAR';
    const failure = await createConnectionStatusReader(async () => { throw new Error(secret); }).read();
    const extra = await createConnectionStatusReader(async () => [{...local(), credential:secret}]).read();
    expect(failure).toEqual({ok:false, reason:'unavailable'}); expect(extra).toEqual(failure);
    expect(JSON.stringify([failure, extra])).not.toContain(secret);
  });

  it('times out a stalled read and ignores its eventual result', async () => {
    vi.useFakeTimers(); let resolve!: (value: unknown) => void;
    const pending = new Promise<unknown>(done => { resolve = done; });
    const result = createConnectionStatusReader(() => pending, 20).read();
    await vi.advanceTimersByTimeAsync(21);
    expect(await result).toEqual({ok:false, reason:'unavailable'});
    resolve([local()]); await Promise.resolve();
  });
});
