import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

// Only the inert module exposes fixture values and substitutes event owners.
function load(changed = true) {
  let now = 100, onNotice;
  const handlers = new Map(), region = {};
  class Element {
    constructor(textContent = '', tagName = 'BUTTON') {
      Object.assign(this, { textContent, tagName, isConnected: true, disabled: false, children: [] });
    }
    closest(selector) { return selector === 'button,summary' ? this : null; }
    matches(selector) { return selector === this.tagName; }
    getAttribute(key) { return this[key] ?? null; }
    getBoundingClientRect() { return { width: 100, height: 40 }; }
  }
  class MutationObserver {
    constructor(callback) { onNotice = callback; }
    observe(node) { assert.equal(node, region); }
    disconnect() { onNotice = null; }
  }
  const document = { hasFocus: () => true, querySelectorAll: selector => selector.startsWith('.visually-hidden') ? [region] : [],
    body: new Element(), activeElement: null };
  const window = { compareBrowserApplications: changed, addEventListener(name, callback) { handlers.set(name, callback); } };
  const script = readFileSync(new URL('./peer.js', import.meta.url), 'utf8')
    .replace('  function targets() {', '  function targets() { if (window.view) return window.view;')
    .replace('  function inspect() {', '  window.checks = { commands, steps, deliveryView, watch, messages, probePoints }; function inspect() {');
  runInNewContext(script, { window, top: window, structuredClone, performance: { now: () => now },
    document, Element, MutationObserver, getComputedStyle: () => ({ visibility: 'visible', display: 'block' }) });
  const api = window.__TAURI_INTERNALS__;
  const { commands, steps, messages } = window.checks;
  function notice(name) {
    region.textContent = messages[name];
    onNotice([{ target: region, type: 'childList', addedNodes: [{ nodeType: 3, data: region.textContent }] }]);
  }
  function focus(name, phase) {
    const node = new Element();
    window.view = { phase, qualified: true, controls: { [name]: node }, active: node };
    document.activeElement = node;
    return node;
  }
  function press(index, change = {}) {
    const [name, phase] = steps[index];
    const target = focus(name, phase);
    const key = { target, key: 'Enter', code: 'Enter', keyCode: 13, isTrusted: true, shiftKey: false,
      ctrlKey: false, altKey: false, metaKey: false, getModifierState: () => false, detail: 0 };
    handlers.get('keydown')({ ...key, ...change });
    handlers.get('click')({ ...key, button: 0, buttons: 0 });
    handlers.get('keyup')(key);
  }
  async function call(index, transform = args => args) {
    const [name, args] = commands[index];
    if (index === 6) api.transformCallback(() => {});
    if (index === 9) window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener('local-search-completed', 81);
    return api.invoke(name, transform(structuredClone(args)));
  }
  const records = [];
  async function through(index) {
    for (let i = 0; i <= index; i++) {
      if (i) press(i - 1);
      while (records.length < steps[i][2]) records.push(await call(records.length));
    }
  }
  async function hold() {
    await through(6);
    press(6);
    await call(19);
    const result = assert.rejects(call(20), /unavailable/);
    focus(changed ? 'check' : 'status', 'pending');
    return { result };
  }
  return { window, document, Element, notice, focus, press, records, call, through, hold,
    visit: window.applicationVisit, checks: window.checks, expire: () => { now += 30001; } };
}

for (const changed of [false, true]) {
  test('exact campaign, adoption, packet and held read for ' + (changed ? 'candidate' : 'original'), async () => {
    const p = load(changed);
    const { result } = await p.hold();
    const [row] = p.records[12].candidates;
    assert.equal(p.records[13].assessmentId, row.assessmentId);
    const packet = p.records[16], { attempt } = p.records[17];
    assert.deepEqual(packet, p.records[15].packets[0]);
    assert.deepEqual(attempt, p.records[18].attempt);
    assert.equal(packet.binding.members.length, 2);
    assert.deepEqual(attempt.documents, [{ ...packet.binding.members[0], controlId: 'cv' }]);
    assert.notEqual(attempt.reviewDigest, packet.operation.reviewDigest);
    assert.equal(p.visit.trace(0).refused, false);
    assert.equal(p.visit.release(), true);
    await result;
    if (changed) {
      p.press(8);
      assert.deepEqual((await p.call(21)).attempt, attempt);
      const next = await p.call(22);
      assert.equal(next.revision, p.records[18].revision + 1);
      assert.deepEqual(next.attempt, { ...attempt, state: 'confirmed', providerReference: 'portal-' + '7419'.repeat(10) });
      p.press(9);
      assert.deepEqual(await p.call(23), p.records[14]);
      assert.deepEqual(await p.call(24), p.records[15]);
    }
    const trace = p.visit.trace(0);
    assert.equal(trace.calls.length, changed ? 25 : 21);
    assert.equal(trace.refused, false);
    assert.throws(() => p.visit.release(), /fixture-refused/);
  });
}

test('rejects premature channel, extra call, untrusted or modified activation and unexpected arguments', async () => {
  for (const change of [{ isTrusted: false }, { ctrlKey: true }, { code: 'KeyX' }, { repeat: true }]) {
    const p = load();
    await p.through(0);
    p.press(0, change);
    await assert.rejects(p.call(1));
  }
  for (const mutate of [input => { input.packet.reviewDigest = '3'.repeat(64); },
    input => { input.assessmentId = input.goalId; }, input => { input.extra = true; }]) {
    const p = load();
    await p.through(5);
    p.press(5);
    await assert.rejects(p.call(17, args => { mutate(args.input); return args; }));
  }
  const p = load();
  await p.through(6);
  await assert.rejects(p.window.__TAURI_INTERNALS__.invoke('manage_companion_application'));
  await assert.rejects(p.call(19));
});

test('wrong attempt, moved focus, timeout or extra read while pending cannot release a result', async () => {
  const crossed = load();
  await crossed.through(5);
  crossed.press(5);
  await crossed.call(17);
  await assert.rejects(crossed.call(18, args => { args.input.attemptId = args.input.goalId; return args; }));
  for (const change of [p => p.expire(), p => p.focus('back', 'pending'), p => assert.rejects(p.call(21))]) {
    const p = load();
    await p.hold();
    await change(p);
    assert.throws(() => p.visit.release());
  }
});

test('crossed individual replies stop before returning a status to the application', async () => {
  for (const change of [row => { row.revision++; }, row => { row.attempt.attemptId = row.attempt.documents[0].fileVersionId; },
    row => { row.attempt.reviewDigest = 'f'.repeat(64); }, row => { row.attempt.documents[0].filename = 'Letter.docx'; }]) {
    const p = load();
    await p.through(5);
    p.press(5);
    await p.call(17);
    const command = p.checks.commands[18];
    command[2] = structuredClone(command[2]);
    change(command[2]);
    await assert.rejects(p.call(18));
    assert.equal(p.visit.trace(0).failure, 'receipt');
  }
});

function panel() {
  const { Element, checks, notice, visit } = load();
  const text = label => new Element(label, 'p');
  const list = (...labels) => {
    const node = new Element('', 'ul');
    node.children = labels.map(label => new Element(label, 'li'));
    node.firstElementChild = node.children[0];
    return node;
  };
  const title = text('Saved documents'), choice = text('Documents selected for this attempt');
  title.nextElementSibling = list('Baker CV.pdf · CV', 'Letter.docx · Cover letter');
  const selected = choice.nextElementSibling = list('Baker CV.pdf · CV · SHA-256 ' + '1'.repeat(64));
  const controls = { heading: text('Apply to this opportunity'), check: new Element('Check browser status'),
    back: new Element('Back to packet'), email: new Element('Review with Gmail'), status: text(checks.messages.uncertain) };
  controls.email.disabled = true;
  const attempt = text('Attempt: 00000000-0000-4000-8000-000000000009');
  const proof = new Element();
  proof.children = [text('Last saved browser status'), text('Unconfirmed'), attempt, choice, selected];
  proof.querySelectorAll = query => ({ h2: [proof.children[0]], h3: [proof.children[1], choice], p: [attempt] })[query] ?? [];
  const buttons = [controls.check, controls.back, controls.email];
  const root = { querySelector: () => controls.status.role ? controls.status : null, querySelectorAll(query) {
    if (query.startsWith('button,')) return buttons;
    if (query.startsWith('[data-delivery-focus=')) return [controls[query.split('"')[1]]];
    return ({ p: [text('Bread production'), text('Verified publication: greenhouse · example-bakery · 42')],
      h2: [title], ul: [title.nextElementSibling, selected], '.delivery-evidence': [proof] })[query] ?? [];
  } };
  checks.watch();
  notice('pending');
  notice('uncertain');
  const check = phase => checks.deliveryView(root, controls, {}, phase);
  function fail() {
    controls.status.textContent = checks.messages.failed;
    notice('pending');
    notice('failed');
  }
  return { check, fail, attempt, selected, controls, buttons, notice, visit };
}

test('retained proof needs the same owners, exact selected document, no channel and one failure notice', () => {
  for (const change of [p => { p.controls.email.disabled = false; }, p => { p.buttons.push({}); },
    p => { p.attempt.textContent += '0'; }, p => { p.attempt.isConnected = false; },
    p => { p.selected.firstElementChild.textContent = 'Letter.docx'; },
    p => { p.selected.children.push(p.selected.firstElementChild); },
    p => { p.selected.children[0] = p.selected.firstElementChild = Object.assign(
      Object.create(Object.getPrototypeOf(p.selected.firstElementChild)), p.selected.firstElementChild); },
    p => { p.controls.status['role'] = 'status'; }]) {
    const p = panel();
    assert.equal(p.check('uncertain'), true);
    p.fail();
    assert.equal(p.check('failed'), true);
    change(p);
    assert.equal(p.check('failed'), false);
  }
  const p = panel();
  p.notice('uncertain');
  assert.equal(p.visit.trace(0).refused, true);
});

test('rounding adjusts only the four corners without hiding a covered central sample', () => {
  const style = { transform: 'none', clipPath: 'none', borderTopLeftRadius: '12px', borderTopRightRadius: '12px',
    borderBottomLeftRadius: '12px', borderBottomRightRadius: '12px' };
  const rect = { left: 0, top: 0, right: 120, bottom: 60 };
  const { probePoints } = load().checks;
  const { original, adjusted } = probePoints(rect, style, true);
  assert.deepEqual(original[4], adjusted[4]);
  for (const i of [0, 2, 6, 8]) assert.notDeepEqual(original[i], adjusted[i]);
  assert.equal(probePoints(rect, { ...style, transform: 'scale(2)' }, true), null);
});
