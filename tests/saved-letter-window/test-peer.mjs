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
const campaignId = key(2), assessmentId = key(3);
const row = { goalId, campaignId, assessmentId };
const get = input({ version: 1, action: 'get', ...row });
const manage = 'manage_goal_packet_candidate';
const library = 'list_career_documents';
const list = 'list_campaign_document_packets';
const read = 'read_campaign_standalone_letter';
const space = { key: ' ', code: 'Space', keyCode: 32 };
const arrow = { key: 'ArrowDown', code: 'ArrowDown', keyCode: 40 };

function load(changed = true) {
  const handlers = new Map();
  class Element {
    tagName = 'BUTTON';
    closest() { return this; }
    getAttribute() { return null; }
    getBoundingClientRect() { return { width: 100, height: 40 }; }
  }
  const status = { textContent: '' };
  let report;
  class MutationObserver {
    constructor(observer) { report = observer; }
    observe(node) { assert.equal(node, status); }
  }
  function announce(...values) {
    report(values.map(textContent => ({ type: 'childList', target: status, addedNodes: [{ textContent }] })));
    status.textContent = values.at(-1);
  }
  const document = { hasFocus: () => true, visibilityState: 'visible',
    querySelectorAll: selector => selector.startsWith('#app >') ? [status] : [], body: new Element() };
  document.activeElement = document.body;
  const window = { compareSavedLetters: changed, addEventListener(name, callback) { handlers.set(name, callback); } };
  const script = readFileSync(new URL('./peer.js', import.meta.url), 'utf8')
    .replace('  function targets() {', '  function targets() { if (window.view) return window.view;')
    .replace('  function inspect() {', '  window.checks = { packetView, verifiedReview, evidence, roundedControl, probePoints, probeHits }; function inspect() {');
  runInNewContext(script, { window, top: window, structuredClone, performance, document, Element, MutationObserver,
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
  function choose(name, phase, next, fault) {
    const source = focus(name, phase), toggle = name === 'copy';
    const target = window.view.controls[next] = toggle ? source : new Element();
    source.tagName = target.tagName = 'INPUT';
    source.type = target.type = toggle ? 'checkbox' : 'radio';
    target.checked = false;
    const key = toggle ? space : arrow;
    edge('keydown', source, key);
    if (toggle && fault !== 'missing release') edge('keyup', source, key);
    target.checked = fault !== 'unchecked';
    document.activeElement = target;
    if (fault === 'substitution') window.view.controls[next] = new Element();
    if (fault !== 'direct') edge('click', target);
    edge('change', target, { isTrusted: fault !== 'untrusted' });
    if (!toggle) edge('keyup', focus(next, phase), arrow);
  }
  return { ...window.__TAURI_INTERNALS__, ...window.__TAURI_EVENT_PLUGIN_INTERNALS__,
    ...window.packetVisit, checks: window.checks, document, focus, edge, activate, choose, announce,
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
const checking = 'Checking the selected assessment…';
const eligible = 'Current eligible assessment.';
async function packet(peer) {
  await start(peer);
  await ordinary(peer, 1);
  peer.activate('prepare', 'goal');
  const candidate = await peer.invoke(manage, get);
  peer.announce(checking, eligible);
  peer.activate('adopt', 'picker');
  const result = await peer.invoke(manage, input({ version: 1, action: 'adopt', ...row, candidateDigest: candidate.candidateDigest }));
  peer.announce(checking);
  assert.equal(result.status, 'adopted');
  assert.deepEqual(result.eligibility.vacancySourceIdentity, candidate.officialIdentity);
  const documents = await readPacket(peer);
  return { documents, context: { campaignId, assessmentId, selection: result.selection } };
}

async function readPacket(peer) {
  const { documents } = await peer.invoke(library, input({ before: null }));
  assert.deepEqual(await peer.invoke(list, page(null)), { packets: [], nextBefore: null });
  assert.equal(documents.length, 2);
  assert.equal(documents[0].duplicateOf, key(13));
  assert.deepEqual(documents[0], { ...documents[1], duplicateOf: key(13), fileVersionId: key(14) });
  return documents;
}

async function earlier(peer, direct) {
  const { documents, context } = await packet(peer);
  peer.choose('copy', 'packet', 'copy');
  peer.choose('cv', 'chosen', 'cover', direct ? 'direct' : '');
  peer.choose('cover', 'letterRole', 'other');
  peer.activate('prepareMaterial', 'assigned');
  const { facts } = await peer.invoke('list_profile_facts');
  assert.deepEqual((await peer.invoke(library, input({ before: null }))).documents, documents);
  const { reviews: [original] } = await peer.invoke('list_campaign_materials', page(null));
  assert.deepEqual(original.draft.facts, facts);
  assert.deepEqual(original.document, documents[1]);
  assert.equal(await peer.invoke('read_campaign_cv_draft', input({ context, draftId: undefined })), null);
  peer.activate('open', 'material');
  return { original, documents, anchor: { vacancy: { kind: 'campaign', campaignId }, assessment: assessmentId,
    selection: context.selection, original: original.operation } };
}

for (const changed of [false, true]) {
  test((changed ? 'Find' : 'Back') + ' requires the verified earlier letter and another fresh packet read', async () => {
    const peer = load(changed);
    const { anchor, documents, original } = await earlier(peer, changed);
    const result = await peer.invoke(read, input(anchor));
    assert.deepEqual(result, { status: 'editable', original: { ...original, letterFileCustody: { status: 'verified' } } });
    peer.announce('The recorded cover letter is readable.');
    documents[1].filename = 'Old projection';
    peer.activate(changed ? 'locate' : 'back', 'review');
    const refreshed = await readPacket(peer);
    assert.deepEqual(refreshed[1], original.document);
    const trace = peer.ledger();
    assert.equal(trace.calls.length, 20);
    assert.equal(trace.refused, false);
    assert.equal(trace.calls[9][1], 'get');
    assert.equal(trace.calls[10][1], 'adopt');
    assert.equal(peer.trace(trace.count).events.length, 0);
    for (const offset of [-1, trace.count + 1, 0.1, true]) assert.equal(peer.trace(offset), null);
    await assert.rejects(peer.invoke(library, input({ before: null })));
  });
}

test('rejects a stale listener, a substituted window, duplicate registration or leaving the goal', async () => {
  for (const issue of ['window', 'duplicate', 'token', 'removed']) {
    const peer = load();
    await start(peer);
    if (issue === 'window' || issue === 'duplicate') {
      for (const [command, args] of goalReads) await peer.invoke(command, args);
      const handler = peer.transformCallback(() => {});
      if (issue === 'duplicate') assert.throws(() => peer.transformCallback(() => {}));
      else await assert.rejects(peer.invoke('plugin:event|listen', { event, target: { kind: 'Any' }, handler }));
    } else {
      await ordinary(peer, 1);
      assert.throws(() => peer.unregisterListener(event, issue === 'token' ? 82 : 81));
    }
    assert.ok(peer.ledger().refused);
  }
});

test('refuses other owners, untrusted or redirected clicks and duplicate, passive or premature reads', async () => {
  for (const issue of ['owner', 'trust', 'repeat', 'phase', 'click', 'retarget', 'evidence', 'automatic', 'double']) {
    const peer = load();
    await start(peer);
    await ordinary(peer, 1);
    if (issue === 'retarget') {
      peer.edge('keydown', peer.focus('prepare', 'goal'));
      peer.edge('click', peer.focus('prepare', 'goal'));
    } else if (issue !== 'automatic') {
      peer.activate(issue === 'owner' ? 'historyEntry' : 'prepare', issue === 'phase' ? 'picker' : 'goal',
        { isTrusted: issue !== 'trust', repeat: issue === 'repeat' }, { detail: Number(issue === 'click') }, issue !== 'evidence');
      if (issue === 'double') await peer.invoke(manage, get);
    }
    await assert.rejects(peer.invoke(manage, get));
    assert.ok(peer.ledger().refused);
  }
});

test('rejects changed source, authority and operation before releasing an original', async () => {
  for (const change of [
    r => { r.vacancy.campaignId = key(21); }, r => { r.assessment = key(22); },
    r => { delete r.selection.postingIndex; }, r => { r.selection.goalId = key(23); },
    r => { r.original.reviewDigest = '0'.repeat(64); }, r => { r.original.operationId = key(24); },
    r => { r.extra = true; },
  ]) {
    const peer = load(), { anchor } = await earlier(peer);
    change(anchor);
    await assert.rejects(peer.invoke(read, input(anchor)));
    assert.equal(peer.ledger().calls.length, 17);
  }
});

test('demands keyboard changes on the exact controls and refuses new commands during role choice', async () => {
  for (const fault of ['untrusted', 'missing release', 'unchecked', 'substitution', 'direct', 'radio', 'unexpected']) {
    const peer = load();
    await packet(peer);
    peer.choose('copy', 'packet', 'copy', fault);
    if (fault === 'radio') peer.choose('cv', 'chosen', 'cover', 'substitution');
    if (fault === 'unexpected') await assert.rejects(peer.invoke('review_campaign_document_packet', {}));
    assert.ok(peer.ledger().refused, fault);
  }
});

test('refuses reordered, repeated or unexpected announcements', async () => {
  for (const messages of [[eligible, checking], [checking, checking], [checking, eligible, eligible], ['Unexpected']]) {
    const peer = load();
    await start(peer);
    await ordinary(peer, 1);
    peer.activate('prepare', 'goal');
    peer.announce(...messages);
    assert.ok(peer.ledger().refused);
  }
});

function node(tagName, textContent, ...children) {
  return { tagName, textContent, isConnected: true, children, firstElementChild: children[0],
    lastElementChild: children.at(-1), closest: () => null, getBoundingClientRect: () => ({ width: 100, height: 24 }) };
}

test('packet fields must belong to the exact qualified choice before probing their paint', () => {
  const { roundedControl, probePoints, probeHits } = load().checks;
  for (const [name, type] of [['copy', 'checkbox'], ['original', 'checkbox'], ['cv', 'radio'],
    ['cover', 'radio'], ['other', 'radio']]) {
    const field = { tagName: 'INPUT', type, contains: item => item === field };
    const view = { route: 'packet', qualified: true, controls: { [name]: field } };
    assert.equal(roundedControl(view, name, field), true);
    assert.equal(roundedControl(view, name, { ...field }), false);
    assert.equal(roundedControl({ ...view, route: 'material' }, name, field), false);
    assert.equal(roundedControl({ ...view, qualified: false }, name, field), false);
    for (const fake of [{ ...field, tagName: 'BUTTON' }, { ...field, type: type === 'radio' ? 'checkbox' : 'radio' }]) {
      assert.equal(roundedControl({ ...view, controls: { [name]: fake } }, name, fake), false);
    }
    const bounds = { left: 2, top: 10, right: 20, bottom: 28 };
    for (const radius of ['0px', '6.4px']) {
      const style = { transform: 'none', clipPath: 'none', borderTopLeftRadius: radius,
        borderTopRightRadius: radius, borderBottomLeftRadius: radius, borderBottomRightRadius: radius };
      const { original, adjusted } = probePoints(bounds, style, roundedControl(view, name, field));
      for (let index = 0; index < 9; index++) {
        const moved = radius !== '0px' && [0, 2, 6, 8].includes(index);
        assert.equal(adjusted[index].some((v, i) => original[index][i] !== v), moved);
        const [left, top] = adjusted[index];
        const hits = probeHits(field, adjusted, (x, y) => x === left && y === top ? null : field);
        assert.deepEqual(Array.from(hits), Array.from({ length: 9 }, (_, i) => i !== index));
      }
      assert.equal(probePoints(bounds, { ...style, clipPath: 'inset(5px)' }, true), null);
      assert.equal(probePoints(bounds, { ...style, transform: 'scale(2)' }, true), null);
    }
  }
});

test('painted corners belong only to the same button', () => {
  const { roundedControl, probePoints, probeHits } = load().checks;
  const other = { tagName: 'INPUT' };
  const button = { tagName: 'BUTTON' };
  const view = { controls: { locate: button, original: other } };
  assert.equal(roundedControl(view, 'locate', button), true);
  assert.equal(roundedControl(view, 'original', other), false);
  assert.equal(roundedControl(view, 'locate', { ...button }), false);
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

function packetRows(peer) {
  const fields = new Map(), ids = new Map();
  const field = (name, value) => {
    const item = node('BUTTON', value);
    fields.set('[data-packet-focus="' + name + '"]', item);
    return item;
  };
  field('back', 'Back');
  field('prepare-material', 'Prepare a document from confirmed facts');
  field('start', 'Review selected documents');
  field('refresh-all', 'Refresh documents and reviews');
  function text(id, value) {
    const item = node('P', value);
    item.id = id;
    ids.set('#' + id, item);
    return item;
  }
  const identity = text('version', 'Cover letter.docx · Version ' + key(13));
  const guidance = text('guide', 'This is the saved version. You decide whether to include it.');
  const go = field('go-to-file', 'Go to this file');
  go.getAttribute = () => 'version guide';
  const notice = node('DIV', '', identity, guidance, go, field('stop-looking', 'Stop looking'));
  function choice(key, caption, type, checked) {
    const item = Object.assign(field(key, ''), { tagName: 'INPUT', id: key, type, checked });
    const label = text(key + '-label', caption);
    label.control = item;
    item.labels = [label];
    item.nextElementSibling = label;
    ids.set('#' + key, item);
    return item;
  }
  function file(version, selected) {
    const item = choice('doc-' + version, 'Cover letter.docx · DOCX\nVersion ' + version, 'checkbox', selected);
    item.hasAttribute = () => !selected;
    item.getAttribute = () => selected ? null : 'guide';
    return { item, getAttribute: () => 'group', classList: { contains: () => !selected },
      querySelectorAll: selector => [selector.endsWith('input') ? item : item.labels[0]] };
  }
  const rows = [file(key(14), true), file(key(13), false)];
  const roles = ['cv', 'cover_letter', 'other'].map((value, i) => Object.assign(
    choice('role-' + key(14) + '-' + value, ['CV', 'Cover letter', 'Other document'][i], 'radio', i === 2),
    { value, name: 'roles', required: true }));
  const clear = field('clear-role-' + key(14), 'Clear role');
  const group = { parentElement: rows[0], contains: child => roles.includes(child) || child === clear,
    getAttribute: () => rows[0].item.labels[0].id };
  peer.document.querySelectorAll = query => ids.has(query) ? [ids.get(query)] : [];
  const root = { querySelectorAll: query => fields.has(query) ? [fields.get(query)] :
    ({ '.packet-file-location': [notice], '.packet-file': rows, 'fieldset.packet-file-roles': [group] })[query] ?? [] };
  const inspect = () => {
    const controls = { heading: node('H1', 'Prepare documents') };
    const valid = peer.checks.packetView(root, 'returned', controls, {});
    return { valid, proof: Array.from(peer.checks.evidence({ controls, route: 'packet' })) };
  };
  return { rows, roles, group, guidance, identity, go, inspect };
}

test('return proof distinguishes the selected copy, unselected original, labels and role ownership', () => {
  const { rows, roles, group, guidance, identity, go, inspect } = packetRows(load());
  assert.deepEqual(inspect(), { valid: true, proof: [1, 2, 0, 0] });
  const [copy, original] = rows.map(row => row.item);
  for (const [node, key, value] of [
    [copy, 'checked', false], [original, 'checked', true], [original, 'indeterminate', true],
    [original.labels[0], 'textContent', copy.labels[0].textContent], [original.labels[0], 'control', copy],
    [roles[2], 'checked', false], [roles[1], 'checked', true], [roles[2], 'value', 'cover_letter'],
    [group, 'parentElement', rows[1]], [guidance, 'textContent', 'Choose this version.'],
    [identity, 'textContent', copy.labels[0].textContent], [go, 'getAttribute', () => 'guide version'],
  ]) {
    const prior = node[key];
    node[key] = value;
    assert.equal(inspect().valid, false, key);
    node[key] = prior;
  }
  rows.reverse();
  assert.equal(inspect().valid, false);
});

test('the saved wording, provenance, digest, review, version and hint must belong to this receipt', () => {
  const peer = load();
  const heading = node('H2', 'Saved document');
  const version = node('P', 'Saved version: ' + key(13));
  const group = node('DIV', '');
  const hint = node('P', 'Finding this file leaves the choice of documents to you.');
  const locate = node('BUTTON', 'Find this file in my packet');
  hint.id = 'hint';
  hint.nextElementSibling = locate;
  locate.getAttribute = () => hint.id;
  locate.dataset = { materialOperation: key(12) };
  peer.document.querySelectorAll = query => query === '#hint' ? [hint] : [];
  version.nextElementSibling = group;
  group.firstElementChild = hint;
  group.querySelectorAll = () => [node('P', '')];
  const evidence = ['Stock assistant · greenhouse / example-depot / 41',
    'Document language: en. Selected text is not translated.', 'Cover letter.docx · Cover letter · ' + 'b'.repeat(64),
    'Stock assistant', 'Verified opportunity', 'Checked stock.', 'Confirmed fact · Stock log · Revision ' + key(6),
    'Review ID: ' + key(12)].map(text => node('P', text));
  heading.parentElement = node('SECTION', '', heading, ...evidence, version, group);
  heading.parentElement.querySelectorAll = () => [version];
  const check = () => peer.checks.verifiedReview({ reviewHeading: heading, edit: node('BUTTON', 'Edit letter'), locate }, {});
  assert.equal(check(), true);
  for (const target of [...evidence, version, hint]) {
    const saved = target.textContent;
    target.textContent = 'Other version';
    assert.equal(check(), false);
    target.textContent = saved;
  }
  locate.dataset.materialOperation = key(14);
  assert.equal(check(), false);
});
