import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

function load() {
  const handlers = new Map();
  const window = { addEventListener(name, callback) { handlers.set(name, callback); } };
  class Element {}
  const document = { hasFocus: () => true, querySelectorAll: () => [], activeElement: new Element() };
  runInNewContext(readFileSync(new URL('./peer.js', import.meta.url), 'utf8'),
    { window, structuredClone, performance, document, Element });
  return { invoke: window.__TAURI_INTERNALS__.invoke, trace: window.listingVisit.trace, handlers, document };
}

test('the immutable bridge returns a listing only for the earlier goal', async () => {
  const { invoke, trace, handlers } = load();
  const { recentGoal } = await invoke('get_today');
  const { goals } = await invoke('list_saved_goals', { input: {} });
  assert.equal(handlers.size, 3);
  assert.equal(recentGoal.title, 'Field studies');
  assert.equal(goals[1].title, 'Laboratory research');
  const opened = await invoke('open_saved_goal_entry', { input: { id: goals[1].id } });
  assert.equal(opened.entry, null);
  const recent = await invoke('get_goal_browser_listings', { goalId: recentGoal.id });
  const earlier = await invoke('get_goal_browser_listings', { goalId: goals[1].id });
  assert.equal(recent.length, 0);
  assert.equal(earlier.length, 1);
  assert.equal(earlier[0].payload.title, 'Research Associate, Materials');
  earlier[0].payload.title = 'Replacement';
  assert.equal((await invoke('get_goal_browser_listings', { goalId: goals[1].id }))[0].payload.title,
    'Research Associate, Materials');
  assert.equal(trace(0).refused, false);
});

test('key witness records only qualified logical aliases and keeps focus and modifier facts', () => {
  const { trace, handlers, document } = load();
  const base = { target: document.activeElement, key: 'ISO_Left_Tab', code: 'Tab', keyCode: 9,
    isTrusted: true, shiftKey: true, ctrlKey: false, altKey: false, metaKey: false, repeat: false,
    getModifierState: name => name === 'AltGraph' };
  const start = trace(0).observedAt;
  for (const change of [{}, { key: 'Unidentified' }, { key: '' }, { keyCode: 0 }, { shiftKey: false },
    { key: 'private label' }]) handlers.get('keydown')({ ...base, ...change });
  document.hasFocus = () => false;
  handlers.get('keyup')(base);
  const result = trace(0);
  assert.deepEqual([...result.events].map(event => event.key),
    ['x11-reverse-tab', 'unidentified', 'empty', 'other', 'other', 'other', 'x11-reverse-tab']);
  assert.equal(result.events[0].focused, true);
  assert.equal(result.events[0].altGraph, true);
  assert.equal(result.events.at(-1).focused, false);
  assert(result.events.every(event => event.observedAt >= start && event.observedAt <= result.observedAt));
});

test('wrong arguments and all listing effects permanently refuse the bridge', async () => {
  for (const [command, args] of [['get_today', { extra: true }],
    ['get_goal_browser_listings', { goalId: 'foreign' }], ['assign_browser_listing', {}],
    ['list_goal_campaign_shortlist', { goalId: '123e4567-e89b-42d3-a456-426614174001' }]]) {
    const { invoke, trace } = load();
    await assert.rejects(invoke(command, args));
    await assert.rejects(invoke('get_today'));
    assert.equal(trace(0).refused, true);
    assert.equal(trace(0).calls.length, 0);
  }
});
