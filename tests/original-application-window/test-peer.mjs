import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const list = 'list_application_followup_history', get = 'get_application_followup', read = 'read_approved_application';
const input = ({ attemptId, previewId }) => ({ input: { attemptId, previewId } });

function load(changed = true) {
  let now = 100;
  const handlers = new Map();
  class Element {
    closest() { return this; }
    getAttribute() { return null; }
    getBoundingClientRect() { return { width: 100, height: 40 }; }
  }
  const document = { hasFocus: () => true, visibilityState: 'visible', querySelectorAll: () => [],
    body: new Element(), activeElement: null };
  document.activeElement = document.body;
  const window = { compareOriginalApplications: changed, addEventListener(name, callback) { handlers.set(name, callback); } };
  const script = readFileSync(new URL('./peer.js', import.meta.url), 'utf8')
    .replace('  function targets() {', '  function targets() { if (window.view) return window.view;')
    .replace('  function inspect() {', '  window.checks = { noteReading, evidence, documentView, disclosed, roundedControl, probePoints, applicationsOwner, ringStyle, helpHit }; function inspect() {');
  runInNewContext(script, { window, top: window, structuredClone, performance: { now: () => now }, document, Element,
    scrollX: 0, scrollY: 0, getComputedStyle: () => ({ visibility: 'visible', display: 'block' }) });
  const note = Object.assign(new Element(), { tagName: 'TEXTAREA', id: 'followup-response-note',
    isConnected: true, readOnly: false, disabled: false, value: '', selectionStart: 0,
    selectionEnd: 0, selectionDirection: 'forward' });
  function focus(name, phase, qualified = true) {
    const target = name === 'note' ? note : new Element();
    document.activeElement = target;
    window.view = { controls: { [name]: target }, phase, qualified, active: target };
    return target;
  }
  function edge(kind, target, overrides = {}) {
    handlers.get(kind)({ target, isTrusted: true, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false,
      key: 'Enter', code: 'Enter', keyCode: 13, button: 0, buttons: 0, detail: 0, getModifierState: () => false, ...overrides });
  }
  function activate(name, phase, key = {}, click = {}, qualified = true) {
    const target = focus(name, phase, qualified);
    edge('keydown', target, key);
    edge('click', target, click);
    edge('keyup', target);
  }
  return { ...window.__TAURI_INTERNALS__,
    ...window.applicationVisit, checks: window.checks, document, focus, edge, activate,
    expire: () => { now += 4000; }, ledger: () => window.applicationVisit.trace(0) };
}

async function selected(peer) {
  assert.deepEqual(await peer.invoke('get_today'), { recentGoal: null });
  peer.activate('applications', 'today');
  const { applications } = await peer.invoke(list);
  const [sent, earlier] = applications;
  assert.equal(applications.length, 2);
  assert.equal(earlier.role, sent.role);
  assert.equal(earlier.goalId, sent.goalId);
  assert.notEqual(earlier.packetVersion, sent.packetVersion);
  assert.equal(sent.receipt.attemptId, sent.attemptId);
  assert.equal(earlier.receipt, null);
  peer.activate('unconfirmed', 'list');
  assert.equal((await peer.invoke(get, input(earlier))).previewId, earlier.previewId);
  return { sent, earlier };
}

function typeNote(peer, text = 'ask', name = 'note') {
  const target = peer.focus(name, 'unconfirmed');
  for (const key of text) {
    const upper = key.toUpperCase();
    const event = { key, code: 'Key' + upper, keyCode: upper.charCodeAt(0) };
    peer.edge('keydown', target, event);
    if (name === 'note') {
      target.value += key;
      target.selectionStart = target.selectionEnd = target.value.length;
    }
    peer.edge('keyup', target, event);
  }
  return target;
}

async function finish(peer, sent) {
  peer.activate('back', 'unconfirmed');
  const { applications } = await peer.invoke(list);
  assert.deepEqual(applications[0], sent);
  peer.activate('sent', 'list');
  assert.equal((await peer.invoke(get, input(sent))).attemptId, sent.attemptId);
  peer.activate('back', 'sent');
  await peer.invoke(list);
  const { count, refused } = peer.ledger();
  assert.equal(refused, false);
  assert.equal(peer.trace(count).events.length, 0);
  for (const offset of [-1, count + 1, true, 0.1]) assert.equal(peer.trace(offset), null);
  await assert.rejects(peer.invoke(read, input(sent)));
}

test('only the response field and buttons use measured corners with five fixed interior samples', () => {
  const { roundedControl, probePoints } = load().checks;
  const note = { tagName: 'TEXTAREA', id: 'followup-response-note' };
  assert.equal(roundedControl(note, 'note'), true);
  assert.equal(roundedControl(note, 'next'), false);
  assert.equal(roundedControl({ ...note, id: 'next-step' }, 'note'), false);
  assert.equal(roundedControl({ tagName: 'BUTTON' }, 'retry'), true);
  const style = { transform: 'none', clipPath: 'none', borderTopLeftRadius: '12px', borderTopRightRadius: '12px',
    borderBottomLeftRadius: '12px', borderBottomRightRadius: '12px' };
  const rect = { left: 10, top: 12, right: 180, bottom: 112 };
  const { original, adjusted } = probePoints(rect, style, true);
  for (const index of [1, 3, 4, 5, 7]) assert.deepEqual(original[index], adjusted[index]);
  for (const index of [0, 2, 6, 8]) assert.notDeepEqual(original[index], adjusted[index]);
  assert.equal(probePoints(rect, { ...style, borderTopLeftRadius: 'invalid' }, true), null);
});

test('only the original adjacent description in the saved Applications row owns the focus context', () => {
  const { checks, document } = load();
  const heading = { textContent: 'Saved work', matches: () => true, nextElementSibling: {} };
  const help = { matches: selector => selector === 'p', textContent: 'Check outcomes and follow up.' };
  const button = { matches: () => true, textContent: 'Applications', nextElementSibling: help };
  const row = { matches: () => true, firstElementChild: button, parentElement: heading.nextElementSibling,
    children: [button, help] };
  button.parentElement = row;
  const descriptions = [help];
  document.querySelectorAll = selector => selector === '#saved-heading' ? [heading] : descriptions;
  const owns = () => checks.applicationsOwner(button);
  assert.equal(owns(), true);
  assert.equal(checks.helpHit(help, button, button), help);
  assert.equal(checks.helpHit(help, button, help), help);
  for (const cover of [null, row, { ...button }, { ...help }]) assert.equal(checks.helpHit(help, button, cover), null);
  descriptions.push({ ...help });
  assert.equal(owns(), false);
  descriptions.pop();
  button.parentElement = { ...row, parentElement: {} };
  assert.equal(owns(), false);
  button.parentElement = row;
  button.nextElementSibling = { ...help };
  assert.equal(owns(), false);
  descriptions[0] = row.children[1] = button.nextElementSibling;
  assert.equal(owns(), false);
});

test('a visible transparent zero-inset pseudo-element must carry the actual focus outline', () => {
  const { checks } = load();
  const bounds = { top: 5, left: 10, right: 410, bottom: 155 };
  const style = { content: '""', position: 'absolute', display: 'block', visibility: 'visible', opacity: '1',
    transform: 'none', clipPath: 'none', boxShadow: 'none', filter: 'none', backgroundImage: 'none', backgroundColor: 'rgba(0, 0, 0, 0)',
    width: '400px', height: '150px', outlineStyle: 'solid', outlineWidth: '3px', outlineOffset: '3px',
    outlineColor: 'rgb(21, 78, 117)' };
  for (const side of ['Top', 'Left', 'Bottom', 'Right']) {
    style[side.toLowerCase()] = style['margin' + side] = style['padding' + side] = style['border' + side + 'Width'] = '0px';
  }
  assert.equal(checks.ringStyle(style, bounds, false), true);
  assert.equal(checks.ringStyle({ ...style, outlineColor: 'rgb(137, 200, 242)' }, bounds, true), true);
  for (const change of [{ content: 'none' }, { visibility: 'hidden' }, { opacity: '0' }, { position: 'fixed' },
    { bottom: '1px' }, { marginLeft: '1px' }, { height: '151px' }, { backgroundColor: 'white' },
    { transform: 'translateY(1px)' }, { outlineColor: 'transparent' }, { outlineStyle: 'none' },
    { outlineWidth: '2px' }, { outlineOffset: '1px' }]) {
    assert.equal(checks.ringStyle({ ...style, ...change }, bounds, false), false);
  }
});

test('the original visit reads only list and follow-up on each attempt', async () => {
  const peer = load(false);
  const { sent } = await selected(peer);
  await finish(peer, sent);
  assert.deepEqual(Array.from(peer.ledger().calls, row => row[0]), ['get_today', list, get, list, get, list]);
});

test('one crossed answer, explicit retry, expanded summaries and two distinct late answers', async () => {
  const peer = load();
  const { earlier, sent } = await selected(peer);
  typeNote(peer);
  peer.activate('open', 'unconfirmed');
  const first = peer.invoke(read, input(earlier));
  peer.focus('review', 'pending');
  assert.equal(peer.release(), true);
  assert.equal((await first).previewId, sent.previewId);
  peer.activate('retry', 'failed');
  const retry = peer.invoke(read, input(earlier));
  peer.focus('review', 'pending');
  assert.equal(peer.release(), true);
  const original = await retry;
  assert.equal(original.packetVersion, earlier.packetVersion);
  assert.notEqual(original.goalTitle, earlier.goalTitle);
  assert.equal(original.form.message, 'Please see my work.\n<em>Original</em>');
  assert.deepEqual(original.documents[0].paragraphs, ['Earlier profile', '', 'A'.repeat(108)]);
  peer.activate('cv', 'approved');
  peer.activate('letter', 'cv');
  peer.activate('close', 'both');
  typeNote(peer, 'a');
  peer.activate('open', 'unconfirmed');
  const moved = peer.invoke(read, input(earlier));
  peer.focus('close', 'pending');
  assert.equal(peer.release(), true);
  assert.deepEqual(await moved, original);
  peer.activate('close', 'approved');
  peer.activate('open', 'unconfirmed');
  const closed = peer.invoke(read, input(earlier));
  peer.activate('close', 'pending');
  peer.focus('open', 'unconfirmed');
  assert.equal(peer.release(), true);
  assert.deepEqual(await closed, original);
  await finish(peer, sent);
  assert.deepEqual(Array.from(peer.ledger().calls, row => row[1]),
    [null, null, 'unconfirmed', 'crossed', 'retry', 'moved', 'closed', null, 'sent', null]);
  assert.equal(JSON.stringify(peer.ledger()).includes(original.form.replyAddress), false);
});

test('only the unchanged live note can report bounded selection evidence', async () => {
  const peer = load();
  await selected(peer);
  const note = typeNote(peer);
  const reading = () => peer.checks.noteReading(note);
  const [id] = reading();
  assert.deepEqual(Array.from(reading()), [id, 'ask', 3, 3, 'forward']);
  for (const patch of [{ selectionStart: -1 }, { selectionStart: 1.5 }, { selectionEnd: 1 },
    { selectionEnd: 4 }, { selectionDirection: 'other' }, { isConnected: false },
    { value: 'else' }, { disabled: true }, { readOnly: true }, { id: 'replacement' }]) {
    const original = { ...note };
    Object.assign(note, patch);
    assert.equal(reading(), null);
    Object.assign(note, original);
  }
  peer.document.activeElement = { ...note };
  assert.equal(peer.checks.noteReading(peer.document.activeElement), null);
  assert.equal(reading(), null);
});

test('refuses typing in a disabled field or continuing before the review closes', async () => {
  for (const readOnly of [true, false]) {
    const peer = load();
    await selected(peer);
    peer.focus('note', 'unconfirmed').readOnly = readOnly;
    typeNote(peer, readOnly ? 'a' : 'aska');
    assert.ok(peer.ledger().refused);
    assert.equal(peer.ledger().calls.length, 3);
  }
});

test('never offers an approval automatically, on the old interface or with altered inputs', async () => {
  for (const issue of ['automatic', 'old', 'attempt', 'preview', 'extra', 'save', 'send', 'listener', 'wrong-note', 'wrong-owner']) {
    const peer = load(issue !== 'old');
    const { earlier, sent } = await selected(peer);
    if (issue !== 'automatic' && issue !== 'old') {
      typeNote(peer, issue === 'wrong-note' ? 'aks' : 'ask', issue === 'wrong-owner' ? 'kind' : 'note');
      peer.activate('open', 'unconfirmed');
    }
    const args = input(earlier);
    if (issue === 'attempt') args.input.attemptId = sent.attemptId;
    if (issue === 'preview') args.input.previewId = sent.previewId;
    if (issue === 'extra') args.input.goalId = earlier.goalId;
    const commands = { save: 'save_application_followup', send: 'send_application', listener: 'plugin:event|listen' };
    await assert.rejects(peer.invoke(commands[issue] ?? read, args));
    assert.equal(peer.ledger().calls.length, 3);
    assert.ok(peer.ledger().refused);
  }
});

test('a held read cannot be repeated, redirected, released twice or released at the timeout', async () => {
  for (const issue of ['early', 'duplicate', 'expired', 'background', 'wrong', 'second', 'invalid']) {
    const peer = load();
    const { earlier } = await selected(peer);
    typeNote(peer);
    peer.activate('open', 'unconfirmed');
    if (issue !== 'early') void peer.invoke(read, input(earlier));
    peer.focus(issue === 'wrong' ? 'close' : 'review', 'pending', issue !== 'invalid');
    if (issue === 'expired') peer.expire();
    if (issue === 'background') peer.document.hasFocus = () => false;
    if (issue === 'second') assert.ok(peer.release());
    if (issue === 'duplicate') await assert.rejects(peer.invoke(read, input(earlier)));
    assert.throws(() => peer.release());
    assert.ok(peer.ledger().refused);
  }
});

test('requires a focused trusted Return on the exact next owner', async () => {
  for (const issue of ['owner', 'trust', 'repeat', 'phase', 'click', 'retarget', 'evidence', 'modifier', 'pointer']) {
    const peer = load();
    await peer.invoke('get_today');
    if (issue === 'retarget') {
      peer.edge('keydown', peer.focus('applications', 'today'));
      peer.edge('click', peer.focus('applications', 'today'));
    } else {
      if (issue === 'pointer') peer.edge('mousedown', peer.focus('applications', 'today'));
      peer.activate(issue === 'owner' ? 'create' : 'applications', issue === 'phase' ? 'list' : 'today',
        { isTrusted: issue !== 'trust', repeat: issue === 'repeat', altKey: issue === 'modifier' },
        { detail: Number(issue === 'click') }, issue !== 'evidence');
    }
    await assert.rejects(peer.invoke(list));
    assert.ok(peer.ledger().refused);
  }
});

function node(tagName, textContent, ...children) {
  return { tagName, textContent, isConnected: true, children, lastElementChild: children.at(-1),
    closest: () => null, matches: selector => selector === tagName.toLowerCase() + '.' + (children.length
      ? 'application-original-digest' : 'application-original-text'),
    querySelectorAll: selector => children.filter(row => row.tagName === selector.replace(':scope > ', '').toUpperCase()),
    getBoundingClientRect: () => ({ width: 100, height: 24 }) };
}

test('no contact or crossed material at any point, no residual approval on return or pending', () => {
  const { disclosed } = load().checks;
  for (const phase of ['pending', 'failed', 'approved', 'cv', 'both', 'unconfirmed', 'list', 'sent']) {
    for (const value of ['Private contact', 'unshown@example.invalid', 'Different approval', 'Different document']) {
      assert.equal(disclosed('prefix ' + value, phase), true);
    }
    for (const value of ['CV.docx', 'Earlier profile', 'End of letter', 'c'.repeat(64)]) {
      assert.equal(disclosed(value, phase), !['approved', 'cv', 'both'].includes(phase));
    }
  }
});

test('expanded documents require original paragraph boundaries, names, order and each recorded digest', () => {
  const { documentView } = load().checks;
  const digest = 'b'.repeat(64);
  const cv = node('DETAILS', '', node('SUMMARY', 'CV.docx'), node('P', 'Earlier profile'), node('P', ''),
    node('P', 'A'.repeat(108)), node('P', 'File SHA-256 ' + digest, node('CODE', digest)));
  const content = {};
  assert.equal(documentView(cv, 0, {}, content), true);
  assert.deepEqual(content, {});
  cv.open = true;
  assert.equal(documentView(cv, 0, {}, content), true);
  assert.equal(content.blank, cv.children[2]);
  assert.equal(content.cvDigest, cv.lastElementChild);
  assert.equal(documentView(cv, 1, {}, {}), false);
  for (const [index, wrong] of ['Other.docx', 'Edited', ' ', 'A'.repeat(107), 'File SHA-256 ' + 'c'.repeat(64)].entries()) {
    const saved = cv.children[index].textContent;
    cv.children[index].textContent = wrong;
    assert.equal(documentView(cv, 0, {}, {}), false);
    cv.children[index].textContent = saved;
  }
  cv.children.splice(2, 1);
  assert.equal(documentView(cv, 0, {}, {}), false);
});

test('delivery evidence keeps the receipt with the correct version and attempt', async () => {
  const peer = load();
  const { sent, earlier } = await selected(peer);
  const date = value => {
    const text = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short',
      timeZone: 'UTC' }).format(new Date(value)) + ' UTC';
    const time = node('TIME', text);
    time.dateTime = value;
    return node('DD', text, time);
  };
  const pair = (label, value) => [node('DT', label), typeof value === 'string' ? node('DD', value) : value];
  const facts = node('DL', '', ...pair('Delivery', 'Delivery is unconfirmed.'), ...pair('Goal', earlier.goalTitle),
    ...pair('Source', earlier.source), ...pair('Listing observed', date(earlier.observedAt)),
    ...pair('Reviewed version', earlier.packetVersion), ...pair('Destination', earlier.destination));
  const { evidence } = peer.checks;
  assert.equal(evidence(facts, false, {}), true);
  facts.children[9].textContent = sent.packetVersion;
  assert.equal(evidence(facts, false, {}), false);
  facts.children[8].textContent = 'Submitted version';
  facts.children[1].textContent = 'Sent. The destination confirmed this application.';
  assert.equal(evidence(facts, true, {}), false);
  facts.children.push(...pair('Receipt', sent.receipt.receiptId), ...pair('Received', date(sent.receipt.receivedAt)));
  assert.equal(evidence(facts, true, {}), true);
  assert.equal(evidence(facts, false, {}), false);
  facts.children[13].textContent = earlier.attemptId;
  assert.equal(evidence(facts, true, {}), false);
});
