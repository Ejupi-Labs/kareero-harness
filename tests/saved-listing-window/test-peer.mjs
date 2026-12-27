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

function probeHelpers() {
  const source = readFileSync(new URL('./peer.js', import.meta.url), 'utf8')
    .replace('  function measure(node, rounded = false) {',
      '  window.__probe = { probePoints, probeHits };\n  function measure(node, rounded = false) {');
  const window = { addEventListener() {} };
  class Element {}
  runInNewContext(source, { window, structuredClone, performance, document: { hasFocus: () => true }, Element });
  return window.__probe;
}

const roundedStyle = radius => ({ transform: 'none', clipPath: 'none', borderTopLeftRadius: radius,
  borderTopRightRadius: radius, borderBottomLeftRadius: radius, borderBottomRightRadius: radius });

test('rounded probes retain interior points and reject genuine overlays', () => {
  const { probePoints, probeHits } = probeHelpers();
  const box = { left: 10, top: 20, right: 110, bottom: 60 };
  for (const radius of ['7.2px', '14.4px']) {
    const result = probePoints(box, roundedStyle(radius), true);
    assert.equal(result.original.length, 9); assert.equal(result.adjusted.length, 9);
    assert.deepEqual([...result.adjusted[4]], [...result.original[4]]);
    assert.notDeepEqual([...result.adjusted[0]], [...result.original[0]]);
    const r = Number.parseFloat(radius);
    const inShape = (x, y) => {
      const dx = Math.min(x - box.left, box.right - x), dy = Math.min(y - box.top, box.bottom - y);
      return dx >= r || dy >= r || ((dx - r) / r) ** 2 + ((dy - r) / r) ** 2 <= 1;
    };
    const button = {};
    const node = { contains: value => value === button };
    const rectangle = probeHits(node, result.original, (x, y) => inShape(x, y) ? button : null);
    const painted = probeHits(node, result.adjusted, (x, y) => inShape(x, y) ? button : null);
    assert(rectangle.includes(false)); assert(painted.every(Boolean));
    const overlay = probeHits(node, result.adjusted, (x, y) => x > 45 && x < 75 && y > 30 && y < 50 ? null : button);
    assert.equal(overlay[4], false);
    const clipped = probeHits(node, result.adjusted, (_x, y) => y < 50 ? button : null);
    assert(clipped.includes(false));
  }
});

test('rectangles are unchanged and invalid shapes fail closed', () => {
  const { probePoints } = probeHelpers();
  const box = { left: 0, top: 0, right: 100, bottom: 50 };
  for (const [style, adjusted] of [[roundedStyle('0px'), true], [{}, false]]) {
    const value = probePoints(box, style, adjusted);
    assert.deepEqual(JSON.parse(JSON.stringify(value.original)), JSON.parse(JSON.stringify(value.adjusted)));
  }
  for (const style of [{ ...roundedStyle('7px'), transform: 'matrix(1,0,0,1,0,0)' },
    { ...roundedStyle('7px'), clipPath: 'circle(50%)' }, roundedStyle('50%'), roundedStyle('-1px'), roundedStyle('bad')]) {
    assert.equal(probePoints(box, style, true), null);
  }
  assert.equal(probePoints({ ...box, right: 1 }, roundedStyle('0px'), true), null);
});


test('fractional rounded arcs stay painted under integer floor and ceil', () => {
  const { probePoints } = probeHelpers();
  for (const radius of [7.2, 14.4]) {
    for (const offset of [.1, .49, .9]) {
      const box = { left: 10 + offset, top: 20 + offset, right: 110 + offset, bottom: 60 + offset };
      const points = probePoints(box, roundedStyle(radius + 'px'), true);
      const inside = (x, y) => {
        const dx = Math.min(x - box.left, box.right - x), dy = Math.min(y - box.top, box.bottom - y);
        return dx >= 0 && dy >= 0 && (dx >= radius || dy >= radius ||
          ((dx - radius) / radius) ** 2 + ((dy - radius) / radius) ** 2 <= 1);
      };
      for (let i = 0; i < 9; i++) {
        const before = points.original[i], after = points.adjusted[i];
        if (inside(...before)) assert.deepEqual([...after], [...before]);
        else for (const roundX of [Math.floor, Math.ceil]) for (const roundY of [Math.floor, Math.ceil])
          assert(inside(roundX(after[0]), roundY(after[1])), `radius ${radius}, offset ${offset}, point ${i}`);
      }
    }
  }
  assert.equal(probePoints({left: 0, top: 0, right: 100, bottom: 50}, roundedStyle('9'.repeat(400) + 'px'), true), null);
});
