import { describe, expect, it, vi } from 'vitest';
import { createNativeConnectionActions, validModel, validPort } from './native-connection-actions';

const requestId = '11111111-1111-4111-8111-111111111111';
const id = '22222222-2222-4222-8222-222222222222';
const generation = '33333333-3333-4333-8333-333333333333';

describe('native connection action boundary', () => {
  it('sends exact non-secret native inputs and rejects an uncorrelated result', async () => {
    const call = vi.fn(async () => ({requestId, outcome: 'configured', connection: null}));
    const native = createNativeConnectionActions(call);
    expect(await native.act(requestId, {kind: 'configure', route: {kind: 'local_server', port: 11434, model: 'example'}})).toEqual({requestId, outcome: 'configured', connection: null});
    expect(call).toHaveBeenCalledExactlyOnceWith('configure_provider_connection', {input: {requestId, route: {kind: 'local_server', port: 11434, model: 'example'}}});
    call.mockResolvedValueOnce({requestId: id, outcome: 'configured', connection: null});
    expect(await native.act(requestId, {kind: 'configure', route: {kind: 'api_key', model: 'example'}})).toBeNull();
  });

  it('keeps Gmail disconnect and Google revocation separate and bound to the generation', async () => {
    const call = vi.fn(async () => ({requestId, outcome: 'disconnected', connection: null}));
    const native = createNativeConnectionActions(call);
    await native.act(requestId, {kind: 'disconnect', id, generation, connectionKind: 'gmail'});
    expect(call).toHaveBeenLastCalledWith('disconnect_provider_connection', {input: {requestId, id, generation, kind: 'gmail'}});
    await native.act(requestId, {kind: 'revoke', id, generation});
    expect(call).toHaveBeenLastCalledWith('revoke_google_grant', {input: {requestId, id, generation}});
  });

  it('fails closed on malformed outcomes, unknown fields and errors', async () => {
    const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async () => ({requestId, outcome: 'configured', connection: null, extra: 'secret'}));
    const native = createNativeConnectionActions(call);
    expect(await native.act(requestId, {kind:'configure', route:{kind:'api_key', model:'example'}})).toBeNull();
    call.mockRejectedValueOnce(new Error('private data'));
    expect(await native.act(requestId, {kind:'gmail', clientId:'example.apps.googleusercontent.com', useNativeClientSecret:true})).toBeNull();
  });

  it('only accepts a matching authoritative settled check and never repeats the action', async () => {
    const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async () => ({requestId, state:'settled', result:{requestId, outcome:'cancelled', connection:null}}));
    const native = createNativeConnectionActions(call);
    expect(await native.check(requestId)).toEqual({state:'settled', result:{requestId, outcome:'cancelled', connection:null}});
    call.mockResolvedValueOnce({requestId, state:'settled', result:{requestId:id, outcome:'configured', connection:null}});
    expect(await native.check(requestId)).toEqual({state:'unknown', result:null});
    expect(call.mock.calls.every(([command]) => command === 'read_provider_connection_action')).toBe(true);
  });

  it('validates bounded ports, model identifiers and reported lists', async () => {
    expect([validPort(0), validPort(65536), validPort(11434)]).toEqual([false,false,true]);
    expect([validModel('auto', true), validModel('vendor/model', true), validModel('vendor/model')]).toEqual([false,false,true]);
    const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async () => ({outcome:'available', models:[{id:'example',label:'Example',source:'reported'}]}));
    const native = createNativeConnectionActions(call);
    expect((await native.models({kind:'local_server',port:11434})).models).toHaveLength(1);
    call.mockResolvedValueOnce({outcome:'available',models:[{id:'example',label:'Bad\nlabel',source:'reported'}]});
    expect(await native.models({kind:'local_server',port:11434})).toEqual({outcome:'unavailable',models:[]});
    expect(await native.models({kind:'local_server',port:0})).toEqual({outcome:'unavailable',models:[]});
    expect(call).toHaveBeenCalledTimes(2);
  });

  it('refuses invalid Google client IDs before invoking native code', async () => {
    const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>();
    const native = createNativeConnectionActions(call);
    for (const clientId of ['abc', 'bad_id.apps.googleusercontent.com', 'x.apps.googleusercontent.com.evil']) {
      expect(await native.act(requestId, {kind:'gmail',clientId,useNativeClientSecret:false})).toBeNull();
    }
    expect(call).not.toHaveBeenCalled();
  });

  it('passes only the public client ID and native-secret choice for Gmail consent', async () => {
    const call = vi.fn(async () => ({requestId,outcome:'cancelled',connection:null}));
    await createNativeConnectionActions(call).act(requestId,{kind:'gmail',clientId:'example.apps.googleusercontent.com',useNativeClientSecret:true});
    expect(call).toHaveBeenCalledExactlyOnceWith('connect_gmail_account', {input:{requestId,clientId:'example.apps.googleusercontent.com',useNativeClientSecret:true}});
  });

  it('accepts only a well-formed native marker and positive exact acknowledgement', async () => {
    const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async () => ({requestId:null,state:'none',result:null}));
    const native = createNativeConnectionActions(call);
    expect(await native.latest()).toEqual({requestId:null,state:'none',result:null});
    expect(call).toHaveBeenLastCalledWith('read_provider_connection_action',{input:{requestId:null}});
    call.mockResolvedValueOnce({requestId,state:'unknown',result:null});
    expect(await native.latest()).toEqual({requestId,state:'unknown',result:null});
    call.mockResolvedValueOnce({requestId,state:'pending',result:null});
    expect(await native.acknowledge(requestId)).toBe(false);
    call.mockResolvedValueOnce({requestId:null,state:'none',result:null});
    expect(await native.acknowledge(requestId)).toBe(true);
    expect(call).toHaveBeenLastCalledWith('acknowledge_provider_connection_action',{input:{requestId}});
    call.mockResolvedValueOnce({requestId:null,state:'none',result:null,extra:'private'});
    expect(await native.latest()).toEqual({requestId:null,state:'unavailable',result:null});
  });

  it('reads legacy catalog state without arguments and starts only the explicit preparation command', async () => {
    const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async name => name === 'get_provider_catalog_state' ? 'legacyReconnectionRequired' : {requestId,outcome:'prepared',connection:null});
    const native = createNativeConnectionActions(call);
    expect(await native.catalog()).toBe('legacyReconnectionRequired');
    expect(call).toHaveBeenLastCalledWith('get_provider_catalog_state');
    expect(await native.act(requestId,{kind:'legacy'})).toEqual({requestId,outcome:'prepared',connection:null});
    expect(call).toHaveBeenLastCalledWith('prepare_provider_legacy_reconnection',{input:{requestId}});
  });
  it('checks one exact saved local connection and accepts only its closed echo', async () => {
    const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>();
    const native = createNativeConnectionActions(call);
    const envelope = {version: 1, connectionId: id, generation};
    for (const status of ['stale', 'unavailable', 'needs_model', 'incompatible'] as const) {
      call.mockResolvedValueOnce({...envelope, status});
      expect(await native.checkSavedLocalModel(id, generation)).toEqual({status});
      expect(call).toHaveBeenLastCalledWith('check_saved_local_model', {input: envelope});
    }
    for (const reason of ['profile_incomplete', 'owner_unverified'] as const) {
      call.mockResolvedValueOnce({...envelope, status: 'evidence_missing', reason});
      expect(await native.checkSavedLocalModel(id, generation)).toEqual({status: 'evidence_missing', reason});
    }
  });

  it('refuses malformed input and foreign or malformed model reports', async () => {
    const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>();
    const native = createNativeConnectionActions(call);
    for (const invalid of ['', 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'.toUpperCase(), requestId.replace('-4111-', '-5111-')]) {
      expect(await native.checkSavedLocalModel(invalid, generation)).toEqual({status: 'unavailable'});
      expect(await native.checkSavedLocalModel(id, invalid)).toEqual({status: 'unavailable'});
    }
    expect(call).not.toHaveBeenCalled();
    const good = {version: 1, connectionId: id, generation, status: 'evidence_missing', reason: 'owner_unverified'};
    for (const reply of [null, [], {...good, connectionId: requestId}, {...good, generation: id},
      {...good, version: 2}, {...good, extra: true}, {...good, reason: 'other'},
      {...good, status: 'needs_model'}, {...good, status: 'ready'},
      {version: 1, connectionId: id, generation, status: 'evidence_missing'}]) {
      call.mockResolvedValueOnce(reply);
      expect(await native.checkSavedLocalModel(id, generation)).toEqual({status: 'unavailable'});
    }
    call.mockRejectedValueOnce(new Error('private'));
    expect(await native.checkSavedLocalModel(id, generation)).toEqual({status: 'unavailable'});
  });

  it('reads how a secret is entered and prefers the window', async () => {
    const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>();
    const native = createNativeConnectionActions(call);
    for (const [nativeEntry, terminalEntry, expected] of [[true, false, 'window'], [true, true, 'window'], [false, true, 'terminal'], [false, false, 'unavailable']] as const) {
      call.mockResolvedValueOnce({nativeEntry, terminalEntry});
      expect(await native.secretEntry()).toBe(expected);
      expect(call).toHaveBeenLastCalledWith('get_secret_entry');
    }
    for (const reply of [null, {nativeEntry: true}, {nativeEntry: 1, terminalEntry: false}, {nativeEntry: true, terminalEntry: false, extra: true}]) {
      call.mockResolvedValueOnce(reply);
      expect(await native.secretEntry()).toBeNull();
    }
    call.mockRejectedValueOnce(new Error('private'));
    expect(await native.secretEntry()).toBeNull();
  });

  it('stops a sign-in by its request and accepts only the matching answer', async () => {
    const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async () => ({requestId, stopped: true}));
    const native = createNativeConnectionActions(call);
    expect(await native.stopSignIn(requestId)).toBe('stopping');
    expect(call).toHaveBeenCalledExactlyOnceWith('stop_gmail_sign_in', {input: {requestId}});
    call.mockResolvedValueOnce({requestId, stopped: false});
    expect(await native.stopSignIn(requestId)).toBe('not_waiting');
    for (const reply of [{requestId: id, stopped: true}, {requestId, stopped: 'yes'}, {requestId, stopped: true, extra: 1}]) {
      call.mockResolvedValueOnce(reply as never);
      expect(await native.stopSignIn(requestId)).toBe('unconfirmed');
    }
    call.mockRejectedValueOnce(new Error('private'));
    expect(await native.stopSignIn(requestId)).toBe('unconfirmed');
    expect(await native.stopSignIn('not-an-id')).toBe('unconfirmed');
    expect(call).toHaveBeenCalledTimes(6);
  });
});
