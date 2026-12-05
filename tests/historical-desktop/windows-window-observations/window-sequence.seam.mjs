import assert from 'node:assert/strict';
import test from 'node:test';
import {checkWindowSequence} from './window-sequence.mjs';

const digest = 'a'.repeat(64);
const closed = {rootExited: true, ownedProcessesZero: true};

function fakeWindow(id, overrides = {}) {
  let clock = 0;
  return {
    bind: async () => ({sessionId: id, appSha256: digest, appPid: 12, hwnd: '0x17',
      targetId: 'target', profileId: 'profile', origin: 'http://tauri.localhost',
      foreground: true, monotonicMs: ++clock}),
    close: async () => closed,
    ...overrides,
  };
}

async function sequence(starts, observe = async () => true) {
  let count = 0;
  const rows = await checkWindowSequence({appSha256: digest, observations: starts.map(() => observe),
    startSession: async () => starts[count++]()});
  return {rows, count};
}

test('only proven no-launch or closed permits another start after failure', async () => {
  for (const state of ['not-launched', 'closed', 'unknown', undefined, 'other']) {
    const {rows, count} = await sequence([
      () => { throw Object.assign(new Error('local detail'), {ownedLaunchState: state}); },
      () => fakeWindow('second'),
    ]);
    const resolved = state === 'closed' || state === 'not-launched';
    assert.equal(count, resolved ? 2 : 1);
    assert.deepEqual(rows[0], {observation: 'unavailable', cleanup: resolved ? state : 'unconfirmed'});
    assert.equal(rows[1].observation, resolved ? 'passed' : 'withheld');
  }
});

test('an empty return or unreadable ownership report withholds subsequent starts', async () => {
  for (const start of [() => null, () => { throw {get ownedLaunchState() { throw new Error(); }}; }]) {
    const {count, rows} = await sequence([start, () => fakeWindow('next')]);
    assert.equal(count, 1);
    assert.equal(rows[0].cleanup, 'unconfirmed');
    assert.equal(rows[1].observation, 'withheld');
  }
});

test('a failed observation survives an incomplete close and later observations are withheld', async () => {
  for (const close of [async () => ({rootExited: true}), async () => ({ownedProcessesZero: true}),
    async () => { throw new Error('local close detail'); }]) {
    const {rows, count} = await sequence([() => fakeWindow('first', {close}), () => fakeWindow('next')], async () => false);
    assert.equal(count, 1);
    assert.deepEqual(rows, [{observation: 'failed', cleanup: 'unconfirmed'}, {observation: 'withheld', cleanup: 'withheld'}]);
  }
});

test('a positive observation needs confirmed process teardown', async () => {
  const {rows, count} = await sequence([
    () => fakeWindow('first', {close: async () => ({rootExited: true, ownedProcessesZero: false})}),
    () => fakeWindow('second'),
  ]);
  assert.equal(count, 1);
  assert.deepEqual(rows, [{observation: 'unavailable', cleanup: 'unconfirmed'}, {observation: 'withheld', cleanup: 'withheld'}]);
});

test('PID, HWND, artifact, foreground and renderer binding remain stable through observation', async () => {
  for (const delta of [{appPid: 15}, {hwnd: '0x19'}, {appSha256: 'b'.repeat(64)}, {foreground: false},
    {targetId: 'new'}, {profileId: 'new'}, {origin: 'other'}, {sessionId: 'next'}, {monotonicMs: 0}]) {
    const session = fakeWindow('local');
    const bind = session.bind;
    const {rows} = await sequence([() => session], async () => {
      session.bind = async () => ({...await bind(), ...delta});
      return true;
    });
    assert.deepEqual(rows, [{observation: 'failed', cleanup: 'closed'}]);
  }
});

test('reused sessions, zero handles and background starts cannot reach an observation', async () => {
  let observed = 0;
  const background = fakeWindow('background'), zero = fakeWindow('zero');
  const backgroundBind = background.bind, zeroBind = zero.bind;
  background.bind = async () => ({...await backgroundBind(), foreground: false});
  zero.bind = async () => ({...await zeroBind(), hwnd: '0x0'});
  const {rows} = await sequence([() => background, () => zero, () => fakeWindow('one'), () => fakeWindow('one')],
    async () => { observed++; return true; });
  assert.equal(observed, 1);
  assert.deepEqual(rows.map(row => row.observation), ['unavailable', 'unavailable', 'passed', 'unavailable']);
});
