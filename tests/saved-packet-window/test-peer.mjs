import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const key = number => '123e4567-e89b-42d3-a456-' + String(number).padStart(12, '0');
const goalId = key(1);
const event = 'local-search-completed';
const goalReads = [
  ['list_goal_campaign_shortlist', { goalId, includeRetainedPanta: true }],
  ['get_goal_browser_listings', { goalId }],
  ['list_goal_manual_listings', { goalId, afterListingId: null }],
  ['list_goal_vacancies', { input: { goalId } }],
];
const input = value => ({ input: value });
const page = before => input({ goalId, before });
const list = 'list_campaign_document_packets';
const check = 'check_campaign_document_packet';
const read = 'read_saved_campaign_packet_cv';
const compare = 'compare_saved_campaign_packet_cv_text';

function load(changed = true) {
  const handlers = new Map();
  class Element {
    closest() { return this; }
    getAttribute() { return null; }
    getBoundingClientRect() { return { width: 100, height: 40 }; }
  }
  const document = { hasFocus: () => true, visibilityState: 'visible', querySelectorAll: () => [],
    body: new Element(), activeElement: null };
  document.activeElement = document.body;
  const window = { compareSavedPackets: changed, addEventListener(name, callback) { handlers.set(name, callback); } };
  const script = readFileSync(new URL('./peer.js', import.meta.url), 'utf8')
    .replace('  function targets() {', '  function targets() { if (window.view) return window.view;')
    .replace('  function inspect() {', '  window.checks = { identified, rowOwner, checkedMember, comparison, exact, measure, detailView, one, roundedControl, probePoints, probeHits }; function inspect() {');
  runInNewContext(script, { window, top: window, structuredClone, performance, document, Element,
    scrollX: 0, scrollY: 0, getComputedStyle: () => ({ visibility: 'visible', display: 'block' }) });
  function focus(name, phase, qualified = true) {
    const target = new Element();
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
  return { ...window.__TAURI_INTERNALS__, ...window.__TAURI_EVENT_PLUGIN_INTERNALS__,
    ...window.packetVisit, checks: window.checks, document, focus, edge, activate,
    ledger: () => window.packetVisit.trace(0) };
}

async function start(peer) {
  const { recentGoal } = await peer.invoke('get_today');
  assert.equal(recentGoal.id, goalId);
  peer.activate('goalEntry', 'today');
  const opened = await peer.invoke('open_saved_goal_entry', input({ id: goalId }));
  assert.deepEqual(opened.goal, recentGoal);
  assert.equal(opened.entry, null);
}
async function ordinary(peer, generation) {
  for (const [command, args] of goalReads) await peer.invoke(command, args);
  const handler = peer.transformCallback(() => {});
  assert.equal(handler, generation);
  const id = await peer.invoke('plugin:event|listen', { event, target: { kind: 'WebviewWindow', label: 'main' }, handler });
  assert.equal(id, generation + 80);
  assert.deepEqual(await peer.invoke('get_goal_search', input({ goalId })), { status: 'absent' });
  assert.deepEqual(await peer.invoke('return_to_goal_search', { goalId, command: { kind: 'read' } }),
    { goalId, checkpoint: null, attempts: [] });
}
async function history(peer) {
  await start(peer);
  await ordinary(peer, 1);
  peer.activate('historyEntry', 'goal');
  peer.unregisterListener(event, 81);
  await peer.invoke('plugin:event|unlisten', { event, eventId: 81 });
  assert.deepEqual(await peer.invoke('list_campaign_materials', page(null)), { reviews: [], nextBefore: null });
}
async function reviewed(peer) {
  await history(peer);
  peer.activate('packets', 'history');
  const result = await peer.invoke(list, page(null));
  assert.equal(result.packets.length, 50);
  assert.equal(result.nextBefore, key(51));
  assert.ok(result.packets.every((packet, index) => packet.state === 'reviewed' && packet.operation.packetVersionId === key(100 - index)));
}
async function older(peer) {
  await reviewed(peer);
  peer.activate('older', 'reviewed');
  const { packets, nextBefore } = await peer.invoke(list, page(key(51)));
  const [first, second] = packets;
  assert.equal(packets.length, 2);
  assert.equal(nextBefore, null);
  assert.equal(first.binding.source.listingTitle, second.binding.source.listingTitle);
  assert.notEqual(first.binding.source.officialSource.tenant, second.binding.source.officialSource.tenant);
  assert.equal(first.binding.campaignId, key(2));
  assert.equal(second.binding.pantaContextId, key(11));
  assert.deepEqual(first.binding.members.map(row => row.role), ['cv', 'cover_letter']);
  return packets;
}
async function chosen(peer) {
  const [packet] = await older(peer);
  peer.activate('campaign', 'older');
  const result = await peer.invoke(check, input({ operation: packet.operation }));
  assert.deepEqual(result, { outcome: 'observed', receipt: packet });
  return { packet, memberIndex: 0, entry: { goalId, campaignId: key(2), vacancyId: packet.binding.selection.vacancyId } };
}

test('the earlier window finishes after an empty history with the subscription retired', async () => {
  const peer = load(false);
  await history(peer);
  assert.equal(peer.ledger().count, 6);
  assert.equal(peer.ledger().calls.length, 11);
  assert.equal(peer.ledger().refused, false);
  assert.equal(peer.trace(6).events.length, 0);
  for (const offset of [-1, 7, 0.1, true]) assert.equal(peer.trace(offset), null);
  await assert.rejects(peer.invoke(list, page(null)));
});

test('the changed visit uses one cursor, immutable versions and a separate exact comparison before returning', async () => {
  const peer = load();
  const reference = await chosen(peer);
  peer.activate('read', 'checked');
  const confirmed = await peer.invoke(read, input(reference));
  assert.equal(confirmed.state, 'confirmed');
  assert.deepEqual(confirmed.reference, reference);
  const { operation, document } = confirmed.review;
  assert.equal(document.fileVersionId, reference.packet.binding.members[0].fileVersionId);
  peer.activate('compare', 'read');
  const result = await peer.invoke(compare, input({ reference, material: { operation, document } }));
  assert.equal(result.state, 'matches');
  assert.deepEqual(result.review, confirmed.review);
  assert.deepEqual(result.paragraphs.map(p => p.text), ['Stock assistant', 'Checked stock.']);
  peer.activate('cvBack', 'compared');
  peer.activate('listBack', 'checked');
  peer.activate('historyBack', 'older');
  peer.activate('goalBack', 'history');
  await ordinary(peer, 2);
  const trace = peer.ledger();
  assert.equal(trace.count, 33);
  assert.equal(trace.calls.length, 23);
  assert.equal(trace.calls[11][1], 'first');
  assert.equal(trace.calls[12][1], 'older');
  assert.deepEqual(trace.calls.slice(16), trace.calls.slice(2, 9));
  assert.equal(trace.refused, false);
  await assert.rejects(peer.invoke(list, page(null)));
});

test('rejects a stale listener, a substituted window, skipped removal and duplicate registration', async () => {
  for (const issue of ['window', 'duplicate', 'token', 'missing', 'second']) {
    const peer = load();
    await start(peer);
    if (issue === 'window' || issue === 'duplicate') {
      for (const [command, args] of goalReads) await peer.invoke(command, args);
      const handler = peer.transformCallback(() => {});
      if (issue === 'duplicate') assert.throws(() => peer.transformCallback(() => {}));
      else await assert.rejects(peer.invoke('plugin:event|listen', { event, target: { kind: 'Any' }, handler }));
    } else {
      await ordinary(peer, 1);
      peer.activate('historyEntry', 'goal');
      if (issue === 'token') assert.throws(() => peer.unregisterListener(event, 82));
      if (issue === 'missing') await assert.rejects(peer.invoke('plugin:event|unlisten', { event, eventId: 81 }));
      if (issue === 'second') {
        peer.unregisterListener(event, 81);
        assert.throws(() => peer.unregisterListener(event, 81));
      }
    }
    assert.ok(peer.ledger().refused);
  }
});

test('refuses other owners, untrusted or redirected clicks and duplicate, passive or premature reads', async () => {
  for (const issue of ['owner', 'trust', 'repeat', 'phase', 'click', 'retarget', 'evidence', 'automatic', 'double']) {
    const peer = load();
    await history(peer);
    if (issue === 'retarget') {
      peer.edge('keydown', peer.focus('packets', 'history'));
      peer.edge('click', peer.focus('packets', 'history'));
    } else if (issue !== 'automatic') {
      peer.activate(issue === 'owner' ? 'find' : 'packets', issue === 'phase' ? 'older' : 'history',
        { isTrusted: issue !== 'trust', repeat: issue === 'repeat' }, { detail: Number(issue === 'click') }, issue !== 'evidence');
      if (issue === 'double') await peer.invoke(list, page(null));
    }
    await assert.rejects(peer.invoke(list, page(null)));
    assert.ok(peer.ledger().refused);
  }
  const peer = load();
  await reviewed(peer);
  await assert.rejects(peer.invoke(list, page(key(51))));
});

test('requires the exact cursor, selected operation, original signature and member position', async () => {
  const wrong = load();
  await reviewed(wrong);
  wrong.activate('older', 'reviewed');
  await assert.rejects(wrong.invoke(list, page(key(52))));
  const other = load();
  const [, panta] = await older(other);
  other.activate('campaign', 'older');
  await assert.rejects(other.invoke(check, input({ operation: panta.operation })));
  for (const change of [
    r => { r.memberIndex = 1; }, r => { r.entry.goalId = key(9); },
    r => { delete r.packet.binding.source.source.freshness; },
    r => { r.packet.binding.members.reverse(); }, r => { r.packet.binding.members[0].contentDigest = '9'.repeat(64); },
    r => { r.packet.operation.reviewDigest = '0'.repeat(64); }, r => { r.extra = true; },
  ]) {
    const peer = load(), reference = await chosen(peer);
    peer.activate('read', 'checked');
    change(reference);
    await assert.rejects(peer.invoke(read, input(reference)));
    assert.equal(peer.ledger().calls.length, 14);
  }
  const peer = load(), reference = await chosen(peer);
  peer.activate('read', 'checked');
  const { review } = await peer.invoke(read, input(reference));
  peer.activate('compare', 'read');
  review.document.byteLength++;
  await assert.rejects(peer.invoke(compare, input({ reference, material: { operation: review.operation, document: review.document } })));
});

function node(tagName, textContent, ...children) {
  return { tagName, textContent, isConnected: true, children, firstElementChild: children[0],
    lastElementChild: children.at(-1), closest: () => null, getBoundingClientRect: () => ({ width: 100, height: 24 }) };
}

test('only the live saved CV feedback and actual buttons use painted corners', () => {
  const { roundedControl, probePoints, probeHits } = load().checks;
  const feedback = { tagName: 'P', matches: query =>
    query === 'section.saved-packet-cv-reader[data-saved-packet-cv-reader] > p.feedback' };
  const other = { tagName: 'P', matches: () => false };
  const read = { tagName: 'BUTTON' };
  const view = { route: 'detail', phase: 'read', controls: { read, status: feedback } };
  assert.equal(roundedControl(view, 'status', feedback), true);
  assert.equal(roundedControl({ ...view, phase: 'compared' }, 'status', feedback), true);
  assert.equal(roundedControl(view, 'read', read), true);
  assert.equal(roundedControl(view, 'status', { ...feedback }), false);
  assert.equal(roundedControl({ ...view, controls: { status: other } }, 'status', other), false);
  assert.equal(roundedControl({ ...view, route: 'list' }, 'status', feedback), false);
  assert.equal(roundedControl({ ...view, phase: 'checked' }, 'status', feedback), false);
  const bounds = { left: 0, top: 0, right: 120, bottom: 60 };
  const style = { transform: 'none', clipPath: 'none', borderTopLeftRadius: '12px',
    borderTopRightRadius: '12px', borderBottomLeftRadius: '12px', borderBottomRightRadius: '12px' };
  const { original, adjusted } = probePoints(bounds, style, true);
  for (const i of [1, 3, 4, 5, 7]) assert.deepEqual(adjusted[i], original[i]);
  for (const i of [0, 2, 6, 8]) assert.notDeepEqual(adjusted[i], original[i]);
  const plain = probePoints(bounds, style, false);
  assert.deepEqual(plain.adjusted, plain.original);
  const target = { contains: element => element === target };
  const covered = probeHits(target, adjusted, (x, y) => x === adjusted[0][0] && y === adjusted[0][1] ? other : target);
  assert.equal(covered.length, 9);
  assert.equal(covered[0], false);
  assert.equal(covered.slice(1).every(Boolean), true);
  assert.equal(probePoints(bounds, { ...style, borderTopLeftRadius: '50%' }, true), null);
});

test('the accessible name must describe the original row and unambiguous owner', async () => {
  const peer = load();
  const [packet, different] = await older(peer);
  const title = node('H2', packet.binding.source.listingTitle);
  const origin = node('P', 'Campaign · Source greenhouse · Tenant east · Posting 41');
  const version = packet.operation.packetVersionId;
  const group = node('DIV', '', title, origin, node('P', 'Packet version ' + version));
  group.id = 'packet-history-' + version;
  const action = node('BUTTON', 'View packet');
  action.getAttribute = name => name === 'aria-describedby' ? group.id : null;
  const row = node('LI', '', group, action);
  peer.document.querySelectorAll = query => query === '#' + group.id ? [group] : [];
  assert.equal(peer.checks.rowOwner(row, packet, group, action), true);
  title.tagName = 'H1';
  assert.equal(peer.checks.rowOwner(row, packet, group, action), false);
  title.tagName = 'H2';
  assert.equal(peer.checks.identified(node('DIV', '', origin, group.lastElementChild), packet), false);
  assert.equal(peer.checks.identified(node('DIV', '', title, group.lastElementChild, origin), packet), false);
  assert.equal(peer.checks.rowOwner(row, different, group, action), false);
  assert.equal(peer.checks.rowOwner(row, packet, group, { ...action }), false);
  peer.document.querySelectorAll = () => [group, group];
  assert.equal(peer.checks.rowOwner(row, packet, group, action), false);
  origin.isConnected = false;
  assert.equal(peer.checks.identified(group, packet), false);
  assert.equal(peer.checks.measure(origin), null);
});

test('the checked packet owns a separate title immediately followed by its two labels', async () => {
  const peer = load();
  const [packet, different] = await older(peer);
  const [cv, letter] = packet.binding.members;
  const title = node('H1', packet.binding.source.listingTitle);
  const source = node('P', 'Campaign · Source greenhouse · Tenant east · Posting 41');
  const version = node('P', 'Packet version ' + packet.operation.packetVersionId);
  const group = node('DIV', '', source, version);
  const status = node('P', '2 saved documents');
  const read = node('BUTTON', 'Read saved CV');
  const name = 'packet-document-' + cv.fileVersionId;
  read.getAttribute = key => key === 'aria-describedby' ? name + ' ' + name + '-version' : null;
  const ids = new Map();
  function member(item, label, ...actions) {
    const id = '#packet-document-' + item.fileVersionId;
    const filename = node('P', item.filename), value = node('P', 'File version ' + item.fileVersionId);
    ids.set(id, filename);
    ids.set(id + '-version', value);
    return node('LI', '', node('H2', label), filename, value, node('P', 'SHA-256 ' + item.contentDigest), ...actions);
  }
  const first = member(cv, 'CV', read), second = member(letter, 'Cover letter');
  first.querySelectorAll = query => query === ':scope > button[data-packet-focus="read-cv-0"]' ? [read] : [];
  peer.document.querySelectorAll = query => ids.has(query) ? [ids.get(query)] : [];
  const files = node('OL', '', first, second);
  files.previousElementSibling = node('P', 'Packet review SHA-256 ' + packet.operation.reviewDigest);
  const root = node('SECTION', '', title, group, status, files);
  title.parentElement = group.parentElement = root;
  title.nextElementSibling = group;
  const selectors = { h1: [title], ':scope > .packet-history-identity': [group],
    ':scope > ol.packet-history-files': [files], ':scope > p[role="status"]': [status],
    button: [node('BUTTON', 'Back to saved packets'), read] };
  root.querySelectorAll = key => selectors[key] ?? [];
  function checkView(issue) {
    const content = {};
    const result = peer.checks.detailView(root, peer.checks.one(root, 'h1'), {}, content);
    assert.equal(result.valid, issue === null);
    assert.equal(result.issue, issue);
    if (!issue) assert.equal(content.origin, group);
  }
  checkView(null);
  for (const [target, field, value, issue = 'identity'] of [
    [selectors, 'h1', [title, title]], [selectors, ':scope > .packet-history-identity', [group, group]],
    [title, 'parentElement', group], [group, 'parentElement', title], [title, 'nextElementSibling', status],
    [title, 'tagName', 'H2'], [title, 'isConnected', false], [title, 'textContent', 'Other role'],
    [group, 'children', [title, source, version]], [group, 'children', [source]], [group, 'children', [version, source]],
    [source, 'tagName', 'SPAN'], [source, 'textContent', source.textContent.replace('east', 'west')],
    [version, 'isConnected', false], [version, 'textContent', 'Packet version ' + different.operation.packetVersionId],
    [status, 'textContent', '1 saved document', 'status'], [files, 'children', [first], 'files'],
  ]) {
    const prior = target[field];
    target[field] = value;
    checkView(issue);
    target[field] = prior;
  }
  checkView(null);
});

test('rejects switched versions and missing or substituted compared paragraphs', async () => {
  const peer = load();
  const { packet } = await chosen(peer);
  const [cv, letter] = packet.binding.members;
  const filename = node('P', cv.filename), version = node('P', 'File version ' + cv.fileVersionId);
  const digest = node('P', 'SHA-256 ' + cv.contentDigest);
  const row = node('LI', '', node('H2', 'CV'), filename, version, digest);
  peer.document.querySelectorAll = query => [query.endsWith('-version') ? version : filename];
  assert.equal(peer.checks.checkedMember(row, cv), true);
  assert.equal(peer.checks.checkedMember(row, letter), false);
  digest.textContent = 'SHA-256 ' + letter.contentDigest;
  assert.equal(peer.checks.checkedMember(row, cv), false);
  const title = node('P', 'Stock assistant'), body = node('P', 'Checked stock.');
  title.dataset = { savedCvParagraph: 'title' };
  body.dataset = { savedCvParagraph: 'body' };
  const words = node('OL', '',
    node('LI', '', title, node('P', 'Verified opportunity · greenhouse / east / 41 · Observation ' +
      key(8) + ' · Text SHA-256 ' + '6'.repeat(64))),
    node('LI', '', body, node('P', 'Confirmed fact · Stock log · Fact ' + key(5) + ' · Revision ' + key(6))));
  assert.equal(peer.checks.comparison(words), true);
  body.textContent = 'Replaced text.';
  assert.equal(peer.checks.comparison(words), false);
  words.children.pop();
  assert.equal(peer.checks.comparison(words), false);
});
