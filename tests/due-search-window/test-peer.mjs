import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

function load(changed, loseDueReply = false) {
  const handlers = new Map();
  const window = { compareDueSearch: changed, loseDueReply,
    addEventListener(name, callback) { handlers.set(name, callback); } };
  class Element { closest() { return this; } }
  let wall = 1_800_000_000_000;
  class Clock extends Date { static now() { return wall; } }
  const document = { hasFocus: () => true, visibilityState: 'visible', querySelectorAll: () => [], activeElement: new Element() };
  const source = readFileSync(new URL('./peer.js', import.meta.url), 'utf8')
    .replace('  function targets() {', '  function targets() { if (window.testTargets) return window.testTargets;');
  runInNewContext(source, { window, top: window, structuredClone, performance, document, Element, Date: Clock });
  const point = (target, user = {}) => ({ target, isTrusted: true, shiftKey: false, ctrlKey: false,
    altKey: false, metaKey: false, button: 0, buttons: 0, clientX: 120, clientY: 210, detail: Number(loseDueReply),
    getModifierState: () => false, ...user });
  return { invoke: window.__TAURI_INTERNALS__.invoke, ...window.dueVisit, handlers, document,
    aim() {
      const checkNode = new Element();
      document.activeElement = checkNode;
      window.testTargets = { route: 'review', checkNode, checkProgress: 'ready', controls: { check: checkNode } };
      return { checkNode, event: (kind, fields) => handlers.get(kind)(point(checkNode, fields)),
        phase: checkProgress => { window.testTargets.checkProgress = checkProgress; } };
    },
    entry() {
      const candidateEntry = new Element();
      const view = window.testTargets;
      Object.assign(view, { checkProgress: 'checked', main: {}, root: {}, heading: {}, status: {},
        savedListing: {}, entryScope: {} });
      Object.assign(view.controls, { candidateEntry, listing: {} });
      document.activeElement = candidateEntry;
      return {
        view,
        activate(key = {}, click = {}) {
          handlers.get('keydown')(point(candidateEntry, { key: 'Enter', code: 'Enter', keyCode: 13, ...key }));
          handlers.get('click')(point(candidateEntry, { detail: 0, ...click }));
          view.entryBusy = true;
        },
        open() {
          const heading = new Element();
          document.activeElement = heading;
          window.testTargets = { main: view.main, root: {}, heading, status: {}, route: 'candidates',
            candidate: { phase: 'pending', steps: {}, candidateGoal: {}, candidateCoverage: {} },
            controls: { candidateBack: {}, candidateCheck: {} } };
          return window.testTargets;
        },
      };
    },
    advance(seconds) { wall += seconds * 1000; } };
}

async function begin(peer) {
  const { recentGoal } = await peer.invoke('get_today');
  const first = await peer.invoke('read_campaign_activity', { input: { version: 1, action: 'first' } });
  assert.equal(first.hasNext, true);
  assert.equal(first.rows[0].goal.id, recentGoal.id);
  const after = { input: { version: 1, action: 'after', campaignId: first.rows[0].campaignId } };
  const page = await peer.invoke('read_campaign_activity', after);
  const before = page.rows[0];
  assert.equal(page.hasPrevious, true);
  assert.equal(before.goal.title, first.rows[0].goal.title);
  assert.notEqual(before.goal.id, first.rows[0].goal.id);
  assert.notEqual(before.query, first.rows[0].query);
  assert.equal(before.nextDue, page.checkedAt - 30);
  const binding = { goalId: before.goal.id, campaignId: before.campaignId, revision: before.revision };
  const select = { input: { version: 1, action: 'select', ...binding } };
  const history = { input: { version: 1, action: 'runs', ...binding, group: 'all', cursor: null } };
  const request = (action, data) => ({ input: { goalId: binding.goalId, action,
    request: { version: 1, campaignId: binding.campaignId, ...data } } });
  const operationId = '423e4567-e89b-42d3-a456-000000000001';
  const results = { input: { version: 1, action: 'run_results', ...binding, operationId, recordKey: 'b'.repeat(64) } };
  return { before, after, select, history, results, status: request('status', { includeChoices: true }),
    candidates: request('recorded_candidates', { expectedRevision: binding.revision, operationId,
      recordKey: results.input.recordKey, step: 'candidate_status' }),
    run: request('run_due', { requestId: operationId,
      expectedRevision: binding.revision, expectedDue: before.nextDue }) };
}

async function reviewed(peer) {
  const fixture = await begin(peer);
  const selection = await peer.invoke('read_campaign_activity', fixture.select);
  assert.deepEqual(selection.row, fixture.before);
  const status = await peer.invoke('goal_campaign_search', fixture.status);
  assert.equal(status.choices.connections.length, 1);
  assert.equal(status.campaigns[0].plan.connectionGeneration, status.choices.connections[0].generation);
  assert.equal(status.campaigns[0].nextDue, fixture.before.nextDue);
  assert.equal(status.campaigns[0].used, fixture.before.used);
  assert.deepEqual(status.campaigns[0].plan.allowedDomains, ['boards.greenhouse.io']);
  fixture.plan = status.campaigns[0].plan;
  return fixture;
}

test('original visits the later saved campaign and returns from earlier completed history', async () => {
  const peer = load(false);
  const { history, before, after } = await begin(peer);
  const recorded = await peer.invoke('read_campaign_activity', history);
  assert.equal(recorded.runs.length, 1);
  assert.equal(recorded.runs[0].revision, before.revision - 1);
  assert.equal(recorded.runs[0].outcome, 'completed');
  assert.deepEqual((await peer.invoke('read_campaign_activity', after)).rows[0], before);
  assert.deepEqual(structuredClone(peer.trace(0).calls), [
    ['get_today', null], ['read_campaign_activity', 'first'], ['read_campaign_activity', 'after'],
    ['read_campaign_activity', 'runs'], ['read_campaign_activity', 'after'],
  ]);
  assert.equal(peer.trace(0).refused, false);
});

test('one prepared occurrence waits for release and the same result is recorded on the original campaign', async () => {
  const peer = load(true);
  const { history, before, after, run, results, status, candidates, plan } = await reviewed(peer);
  let settled = false;
  const waiting = peer.invoke('goal_campaign_search', run).then(reply => { settled = true; return reply; });
  await Promise.resolve();
  assert.equal(settled, false);
  assert.equal(peer.release(), true);
  const reply = await waiting;
  assert.equal(reply.operationId, run.input.request.requestId);
  assert.equal(reply.campaignId, before.campaignId);
  assert.equal(reply.revision, before.revision);
  assert.equal(reply.status, 'completed');
  const aim = peer.aim();
  aim.event('click');
  const checked = await peer.invoke('read_campaign_activity', history);
  let resultArrived = false;
  const reading = peer.invoke('read_campaign_activity', results).then(value => { resultArrived = true; return value; });
  await Promise.resolve();
  assert.equal(resultArrived, false);
  aim.phase('checking');
  assert.equal(peer.releaseResult(), true);
  assert.deepEqual((await reading).run, checked.runs[0]);
  assert.equal(checked.runs[0].candidateCount, 1);
  const entry = peer.entry();
  entry.activate();
  assert.deepEqual(await peer.invoke('read_campaign_activity', results), await reading);
  const current = (await peer.invoke('goal_campaign_search', status)).campaigns[0];
  assert.deepEqual(current.plan, plan);
  assert.equal(current.used, 1);
  assert.equal(current.nextDue, checked.row.nextDue);
  assert.equal(current.attempts[0].operationId, reply.operationId);
  entry.open();
  let arrived = false;
  const candidate = peer.invoke('goal_campaign_search', candidates).then(value => { arrived = true; return value; });
  await Promise.resolve();
  assert.equal(arrived, false);
  assert.equal(peer.releaseCandidate(), true);
  const result = await candidate;
  assert.equal(result.authorized, true);
  assert.equal(result.status, 'shortlisted');
  assert.deepEqual(result.matching, plan.matching);
  assert.equal(result.operationId, reply.operationId);
  assert.equal(result.recordKey, checked.runs[0].recordKey);
  assert.deepEqual(result.candidates, [{ title: 'Rail assistant', sourceUrl: 'https://boards.greenhouse.io/example/jobs/1',
    apiUrl: 'https://boards-api.greenhouse.io/v1/boards/example/jobs/1', stage: 'eligible', reason: 'eligible',
    verificationId: '123e4567-e89b-42d3-a456-000000000401', assessmentId: '123e4567-e89b-42d3-a456-000000000402', rank: 0 }]);
  assert.deepEqual(result.shortlist, [result.candidates[0].assessmentId]);
  const afterRun = (await peer.invoke('read_campaign_activity', after)).rows[0];
  assert.equal(afterRun.nextDue, before.nextDue + 3600);
  assert.equal(afterRun.used, before.used + 1);
  const recorded = await peer.invoke('read_campaign_activity', history);
  assert.deepEqual(recorded.row, afterRun);
  assert.equal(recorded.runs[0].operationId, reply.operationId);
  assert.equal(recorded.runs[0].due, before.nextDue);
  assert.equal(recorded.runs[0].revision, before.revision);
  assert.equal(recorded.runs[0].outcome, 'completed');
  assert.deepEqual((await peer.invoke('read_campaign_activity', after)).rows[0], afterRun);
  assert.deepEqual(structuredClone(peer.trace(0).calls), [
    ['get_today', null], ['read_campaign_activity', 'first'], ['read_campaign_activity', 'after'],
    ['read_campaign_activity', 'select'], ['goal_campaign_search', 'status'], ['goal_campaign_search', 'run_due'],
    ['read_campaign_activity', 'runs'], ['read_campaign_activity', 'run_results'],
    ['read_campaign_activity', 'run_results'], ['goal_campaign_search', 'status'], ['goal_campaign_search', 'recorded_candidates'],
    ['read_campaign_activity', 'after'], ['read_campaign_activity', 'runs'], ['read_campaign_activity', 'after'],
  ]);
  assert.equal(peer.trace(0).refused, false);
  assert.throws(() => peer.release());
  assert.equal(peer.trace(0).failure, 'release');
});

async function retained() {
  const peer = load(true);
  const { history, run, results, status, candidates } = await reviewed(peer);
  const waiting = peer.invoke('goal_campaign_search', run);
  peer.release();
  await waiting;
  const aim = peer.aim();
  aim.event('click');
  await peer.invoke('read_campaign_activity', history);
  const read = peer.invoke('read_campaign_activity', results);
  aim.phase('checking');
  peer.releaseResult();
  await read;
  return { peer, entry: peer.entry(), results, status, candidates };
}

test('only the original focused trusted Return releases the second result read', async () => {
  for (const change of [
    () => {},
    entry => entry.activate({ repeat: true }),
    entry => entry.activate({ isTrusted: false }),
    entry => entry.activate({ key: ' ' }),
    entry => entry.activate({}, { isTrusted: false }),
    entry => entry.activate({}, { detail: 1 }),
    entry => { entry.activate(); entry.view.controls.candidateEntry = {}; },
    entry => { entry.activate(); entry.view.savedListing = {}; },
    entry => { entry.activate(); entry.activate(); },
    entry => { entry.activate(); entry.view.entryBusy = false; },
    (entry, results) => { entry.activate(); results.input.recordKey = 'a'.repeat(64); },
  ]) {
    const { entry, results, peer } = await retained();
    change(entry, results);
    await assert.rejects(peer.invoke('read_campaign_activity', results));
    assert.equal(peer.trace(0).calls.length, 8);
  }
});

async function opening() {
  const { entry, results, peer, status, candidates } = await retained();
  entry.activate();
  await peer.invoke('read_campaign_activity', results);
  await peer.invoke('goal_campaign_search', status);
  return { peer, candidates, panel: entry.open() };
}

test('candidate status refuses wrong authority, operation, key and unplanned inputs', async () => {
  for (const change of [
    input => { input.action = 'candidate_status'; },
    input => { input.request.step = 'advance_candidates'; },
    input => { input.request.step = 'review_candidates'; },
    input => { input.request.reviewDigest = 'c'.repeat(64); },
    input => { input.request.operationId = input.goalId; },
    input => { input.request.recordKey = 'a'.repeat(64); },
    input => { input.request.expectedRevision++; },
    input => { input.request.campaignId = input.goalId; },
    input => { input.goalId = input.request.campaignId; },
    input => { input.request.authorized = true; },
  ]) {
    const { peer, candidates } = await opening();
    change(candidates.input);
    await assert.rejects(peer.invoke('goal_campaign_search', candidates));
    assert.equal(peer.trace(0).calls.length, 10);
  }
});

test('held assessment needs the same heading, original steps, focus and one release', async () => {
  for (const fault of ['early', 'focus', 'steps', 'status', 'settled', 'expired', 'again', 'extra']) {
    const { peer, candidates, panel } = await opening();
    if (fault !== 'early') void peer.invoke('goal_campaign_search', candidates);
    if (fault === 'focus') peer.document.activeElement = panel.controls.candidateBack;
    if (fault === 'steps') panel.candidate.steps = {};
    if (fault === 'status') panel.status = {};
    if (fault === 'settled') panel.candidate.phase = 'eligible';
    if (fault === 'expired') peer.advance(180);
    if (fault === 'again') assert.equal(peer.releaseCandidate(), true);
    if (fault === 'extra') await assert.rejects(peer.invoke('goal_campaign_search', candidates));
    assert.throws(() => peer.releaseCandidate(), /fixture-refused/u);
    assert.equal(peer.trace(0).calls.length, fault === 'early' ? 10 : 11);
  }
});

test('crossed, unscoped, repeated or out-of-order operations refuse before another receipt', async () => {
  for (const change of [
    request => { request.input.goalId = 'foreign'; },
    request => { request.input.request.campaignId = 'foreign'; },
    request => { request.input.request.expectedRevision++; },
    request => { request.input.request.expectedDue++; },
    request => { request.input.request.requestId = 'foreign'; },
    request => { request.input.request.extra = true; },
  ]) {
    const peer = load(true);
    const { run } = await reviewed(peer);
    change(run);
    await assert.rejects(peer.invoke('goal_campaign_search', run));
    await assert.rejects(peer.invoke('goal_campaign_search', run));
    assert.equal(peer.trace(0).calls.length, 5);
  }
  for (const changed of [true, false]) {
    const peer = load(changed);
    const fixture = await begin(peer);
    await assert.rejects(peer.invoke('goal_campaign_search', fixture.status));
    assert.equal(peer.trace(0).calls.length, 3);
  }
  const peer = load(true);
  const { run } = await reviewed(peer);
  void peer.invoke('goal_campaign_search', run);
  await assert.rejects(peer.invoke('goal_campaign_search', run));
  assert.throws(() => peer.release());
  assert.equal(peer.trace(0).calls.length, 6);
});

test('receipt release and additional reads refuse rollback or elapsed wall budget', async () => {
  for (const time of [-1, 180]) {
    const peer = load(true);
    const { run } = await reviewed(peer);
    void peer.invoke('goal_campaign_search', run);
    peer.advance(time);
    assert.throws(() => peer.release());
    assert.equal(peer.trace(0).failure, 'time');
  }
  const peer = load(true);
  assert.throws(() => peer.release());
  await assert.rejects(peer.invoke('get_today'));
  assert.equal(peer.trace(0).calls.length, 0);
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

function visibleReviewFixtures(loseDueReply = false) {
  const script = readFileSync(new URL('./peer.js', import.meta.url), 'utf8')
    .replace('  function targets() {',
      `  window.__test = { reviewGroups, decisionTerms, historyEntry, runDisclosure, savedListing, assessment,
        checkSection, originalReplyOwned, instant, expires, prior,
        pendingPanel(source, panel, heading) {
          completed = prior;
          entry = [null, source, source.action];
          return candidateReview(panel, heading);
        },
      };
      function targets() {`);
  const window = { addEventListener() {}, loseDueReply, compareDueSearch: true };
  const idMatches = [];
  const document = { querySelectorAll: () => idMatches, getElementById: name => idMatches.find(node => node.id === name) };
  const getComputedStyle = node => ({ visibility: node.hidden ? 'hidden' : 'visible', display: 'block' });
  runInNewContext(script, { window, document, getComputedStyle, structuredClone, performance });
  return { ...window.__test, idMatches };
}

function fixtureElement(tagName, textContent = '', ...children) {
  const node = {
    tagName, textContent, children, attrs: {}, hidden: false, isConnected: true, id: '',
    closest: () => null, getBoundingClientRect: () => ({ width: 100, height: 40 }),
    getAttribute(name) { return this.attrs[name] ?? null; },
    get firstElementChild() { return this.children[0] ?? null; },
    querySelectorAll(selector) {
      switch (selector) {
      case ':scope > details.campaign-activity-references': return children.filter(child => child.tagName === 'DETAILS');
      case ':scope > summary': return children.filter(child => child.tagName === 'SUMMARY');
      case ':scope > button': return children.filter(child => child.tagName === 'BUTTON');
      case ':scope > ul': return children.filter(child => child.tagName === 'UL');
      case 'a, button, input, textarea, select, [tabindex]':
        return children.flatMap(child => [
          ...(['A', 'BUTTON', 'INPUT', 'TEXTAREA', 'SELECT'].includes(child.tagName) || child.attrs.tabindex != null ? [child] : []),
          ...child.querySelectorAll(selector),
        ]);
      case ':scope > p': return children.filter(child => child.tagName === 'P');
      case ':scope > .campaign-run-title > h3': return children[0].children.filter(child => child.tagName === 'H3');
      case ':scope > .campaign-run-title > .campaign-identity': return children[0].children.filter(child => child.tagName === 'P');
      default: {
        const id = /^:scope > div\[id="([^"]+)"\]$/u.exec(selector)?.[1];
        if (id) return children.filter(child => child.tagName === 'DIV' && child.id === id);
        throw new Error('unexpected fixture selector');
      }
      }
    },
  };
  return node;
}

test('all three named groups require the ordered visible native term and value pairs', () => {
  const { reviewGroups, instant, expires } = visibleReviewFixtures();
  const group = (name, pairs) => {
    const node = fixtureElement('DIV', '', fixtureElement('DL', '',
      ...pairs.map(([label, value]) => fixtureElement('DIV', '', fixtureElement('DT', label), fixtureElement('DD', value)))));
    node.tabIndex = 0;
    node.attrs = { role: 'group', tabindex: '0', 'aria-label': name };
    return node;
  };
  const authorization = group('Search authorization', [
    ['Runs remaining', '4 of 4'], ['Authorization expires', instant(expires)],
  ]);
  const destination = group('Search destination', [
    ['Provider', 'OpenAI web search · api.openai.com'], ['Model', 'reviewed-search-model'], ['Search domains', 'boards.greenhouse.io'],
  ]);
  const limits = group('Search limits', [
    ['Maximum web searches', '2'], ['Maximum output tokens', '1024'], ['Maximum leads', '3'],
  ]);
  const grid = fixtureElement('DIV', '', authorization, destination, limits);
  assert.deepEqual([...reviewGroups(grid)], [authorization, destination, limits]);
  grid.children = [destination, authorization, limits];
  assert.equal(reviewGroups(grid).length, 0);
  grid.children = [authorization, destination, limits];
  authorization.tabIndex = -1;
  assert.equal(reviewGroups(grid).length, 0);
  authorization.tabIndex = 0;
  const domain = destination.firstElementChild.children[2].children[1];
  domain.hidden = true;
  assert.equal(reviewGroups(grid).length, 0);
  domain.hidden = false;
  domain.textContent = 'another.example.org';
  assert.equal(reviewGroups(grid).length, 0);
});

test('the entire decision block is a unique visible description beside the original Run', () => {
  const { decisionTerms, idMatches } = visibleReviewFixtures();
  const query = fixtureElement('STRONG', 'Rail support jobs');
  const destination = fixtureElement('SPAN', 'OpenAI · boards.greenhouse.io');
  const charge = fixtureElement('SPAN', 'Charges may apply. No application will be sent.');
  const terms = fixtureElement('DIV', [query, destination, charge].map(node => node.textContent).join(' '), query, destination, charge);
  terms.id = 'due-search-terms';
  const run = fixtureElement('BUTTON', 'Run due search');
  run.attrs['aria-describedby'] = terms.id;
  terms.nextElementSibling = run;
  idMatches.push(terms);
  assert.equal(decisionTerms(terms, run), true);
  idMatches.push({ ...terms });
  assert.equal(decisionTerms(terms, run), false);
  idMatches.pop();
  terms.nextElementSibling = { ...run };
  assert.equal(decisionTerms(terms, run), false);
  terms.nextElementSibling = run;
  charge.hidden = true;
  assert.equal(decisionTerms(terms, run), false);
  charge.hidden = false;
  run.attrs['aria-describedby'] += ' unrelated';
  assert.equal(decisionTerms(terms, run), false);
  run.attrs['aria-describedby'] = terms.id;
  query.textContent = 'Library support jobs';
  assert.equal(decisionTerms(terms, run), false);
});

test('first history focus target belongs to the exact first completed row and closed disclosure', () => {
  const { historyEntry, runDisclosure, instant, prior } = visibleReviewFixtures();
  const current = { ...prior, operationId: '423e4567-e89b-42d3-a456-000000000001', revision: 2, candidateCount: 1 };
  const card = run => {
    const summary = fixtureElement('SUMMARY', 'Run ' + run.operationId.slice(0, 8) + '…' + run.operationId.slice(-8));
    const details = fixtureElement('DETAILS', '', summary, fixtureElement('P', 'Scheduled ' + instant(run.due)),
      fixtureElement('P', 'Run ' + run.operationId));
    details.open = false;
    const extra = [];
    if (!run.candidateCount) extra.push(fixtureElement('P', 'No saved candidates.'));
    else {
      const button = fixtureElement('BUTTON', 'Show saved results');
      const results = fixtureElement('DIV');
      results.id = 'saved-results-' + run.operationId;
      results.hidden = true;
      button.attrs = { 'aria-label': 'Show saved results · ' + instant(run.startedAt) + ' · ' + run.operationId,
        'aria-expanded': 'false', 'aria-controls': results.id };
      extra.push(button, results);
    }
    return fixtureElement('ARTICLE', '',
      fixtureElement('DIV', '', fixtureElement('H3', 'Search completed'),
        fixtureElement('P', (run.revision === 2 ? 'Current' : 'Earlier') + ' plan · Revision ' + run.revision)),
      fixtureElement('P', 'Started ' + instant(run.startedAt)), details, ...extra);
  };
  const first = card(prior), completed = card(current), heading = fixtureElement('H2', 'Recorded search history');
  const list = fixtureElement('DIV', '', heading, first);
  assert.equal(historyEntry(list, [prior]), first);
  assert.equal(runDisclosure(first, prior), first.children[2].firstElementChild);
  list.children = [heading, completed, first];
  assert.equal(historyEntry(list, [current, prior]), completed);
  list.children = [heading, first, completed];
  assert.equal(historyEntry(list, [current, prior]), null);
  list.children = [heading, completed, first];
  completed.children[2].open = true;
  assert.equal(historyEntry(list, [current, prior]), null);
  completed.children[2].open = false;
  completed.children[2].children[2].textContent = 'Run ' + prior.operationId;
  assert.equal(historyEntry(list, [current, prior]), null);
});

test('compact visit loses only the reply and preserves the exact saved operation and trusted mouse edges', async () => {
  const peer = load(true, true);
  const { history, before, run, results } = await reviewed(peer);
  const lost = assert.rejects(peer.invoke('goal_campaign_search', run), /fixture-response-lost/u);
  assert.equal(peer.release(), true);
  await lost;
  assert.equal(peer.trace(0).calls.length, 6);
  const aim = peer.aim();
  aim.event('mousedown', { buttons: 1 });
  aim.event('mouseup');
  aim.event('click');
  const page = await peer.invoke('read_campaign_activity', history);
  assert.equal(page.row.used, before.used + 1);
  assert.equal(page.runs[0].operationId, results.input.operationId);
  const waiting = peer.invoke('read_campaign_activity', results);
  aim.phase('checking');
  assert.equal(peer.releaseResult(), true);
  const answer = await waiting;
  assert.deepEqual(answer.run, page.runs[0]);
  assert.deepEqual(answer.candidates, [{ title: 'Rail assistant', domain: 'boards.greenhouse.io' }]);
  assert.deepEqual([...peer.trace(0).events].map(edge => [
    edge.kind, edge.owner, edge.trusted, edge.controlFocus, edge.button, edge.buttons, edge.clientX, edge.clientY,
  ]), [
    ['mousedown', 'check', true, true, 0, 1, 120, 210],
    ['mouseup', 'check', true, true, 0, 0, 120, 210],
    ['click', 'check', true, true, 0, 0, 120, 210],
  ]);
  assert.throws(() => peer.releaseResult(), /fixture-refused/u);
  assert.equal(peer.trace(0).failure, 'release-result');
});

test('rejects automatic checking, untrusted or wrong-method Check, and crossed retained identity', async () => {
  for (const fault of ['automatic', 'untrusted', 'wrong-method', 'wrong-owner', 'wrong-key', 'wrong-operation']) {
    const peer = load(true);
    const { history, run, results } = await reviewed(peer);
    const started = peer.invoke('goal_campaign_search', run);
    assert.equal(peer.release(), true);
    await started;
    const aim = peer.aim();
    if (fault === 'untrusted') aim.event('click', { isTrusted: false });
    if (fault === 'wrong-method') aim.event('click', { detail: 1 });
    if (['wrong-owner', 'wrong-key', 'wrong-operation'].includes(fault)) {
      aim.event('click');
      await peer.invoke('read_campaign_activity', history);
      if (fault === 'wrong-owner') peer.aim();
      if (fault === 'wrong-key') results.input.recordKey = 'a'.repeat(64);
      if (fault === 'wrong-operation') results.input.operationId = '123e4567-e89b-42d3-a456-000000000201';
      await assert.rejects(peer.invoke('read_campaign_activity', results), /fixture-refused/u);
      assert.equal(peer.trace(0).calls.length, 7);
    } else {
      await assert.rejects(peer.invoke('read_campaign_activity', history), /fixture-refused/u);
      assert.equal(peer.trace(0).calls.length, 6);
    }
    assert.equal(peer.trace(0).refused, true);
  }
});

test('saved listing requires the sole inert row and exact independently displayed start and outcome', () => {
  const { savedListing, instant, prior } = visibleReviewFixtures();
  const title = fixtureElement('H2', 'Saved results for this run');
  title.tabIndex = 0;
  title.attrs.tabindex = '0';
  const position = fixtureElement('SPAN', 'Rail assistant');
  const domain = fixtureElement('SPAN', 'boards.greenhouse.io');
  const item = fixtureElement('LI', 'Rail assistant boards.greenhouse.io', position, domain);
  const list = fixtureElement('UL', '', item);
  const disclaimer = fixtureElement('P', 'These listings have not been checked again.');
  const time = fixtureElement('P', 'Recorded start: ' + instant(prior.startedAt));
  const outcome = fixtureElement('P', 'Recorded outcome: Search completed');
  const context = fixtureElement('P', 'One saved candidate from this run. You decide whether to process them.');
  const action = fixtureElement('BUTTON', 'Review candidates');
  action.type = 'button';
  action.tabIndex = 0;
  action.attrs['aria-label'] = 'Review candidates · Rail support jobs · ' + instant(prior.startedAt);
  const status = fixtureElement('P');
  status.attrs.role = 'status';
  const region = fixtureElement('DIV', '', context, action, status);
  region.className = 'recorded-candidate-choice';
  const evidence = fixtureElement('DIV', '', list, disclaimer, time, outcome, region);
  const area = fixtureElement('SECTION', '', title, evidence);
  assert.equal(savedListing(area, evidence, title, prior), item);
  domain.textContent = 'wrong.example.org';
  assert.equal(savedListing(area, evidence, title, prior), null);
  domain.textContent = 'boards.greenhouse.io';
  context.hidden = true;
  assert.equal(savedListing(area, evidence, title, prior), null);
  context.hidden = false;
  action.attrs['aria-label'] += ' unrelated';
  assert.equal(savedListing(area, evidence, title, prior), null);
  action.attrs['aria-label'] = 'Review candidates · Rail support jobs · ' + instant(prior.startedAt);
  list.children.push(item);
  assert.equal(savedListing(area, evidence, title, prior), null);
  list.children.pop();
  area.children.push(fixtureElement('A', 'An active link'));
  assert.equal(savedListing(area, evidence, title, prior), null);
  area.children.pop();
  time.textContent = 'Recorded start: ' + instant(prior.startedAt + 1);
  assert.equal(savedListing(area, evidence, title, prior), null);
  time.textContent = 'Recorded start: ' + instant(prior.startedAt);
  outcome.textContent = 'Recorded outcome: Search incomplete';
  assert.equal(savedListing(area, evidence, title, prior), null);
});


test('pending status belongs to one focused-heading panel beside its retained hidden source', () => {
  const { pendingPanel, instant, prior } = visibleReviewFixtures();
  const el = fixtureElement;
  const back = el('BUTTON', 'Back to saved results'), check = el('BUTTON', 'Check candidate status');
  for (const control of [back, check]) {
    control.tabIndex = 0;
    control.type = 'button';
  }
  check.attrs['aria-disabled'] = 'true';
  const heading = el('H1', 'Rail support jobs'), title = el('H2', 'Retained candidates');
  heading.attrs.tabindex = title.attrs.tabindex = '-1';
  const status = el('P', 'Reading candidate status…');
  status.attrs.role = 'status';
  const content = el('DIV');
  const steps = el('SECTION', '', title, back, status, check, content);
  steps.className = 'recorded-candidate-steps';
  const panel = el('SECTION', '', el('P', 'Support · ' + instant(prior.startedAt)), heading,
    el('P', 'Completed search · 1 candidate. Processing applies to this entire run and may contact the listed sources.'),
    el('DIV', '', steps));
  const source = { hidden: true, nextElementSibling: panel, action: {}, contains(node) { return node === this.action; } };
  const read = () => pendingPanel(source, panel, heading);
  assert.equal(read().phase, 'pending');
  assert.equal(read().status, status);
  assert.equal(pendingPanel(source, panel, { ...heading }), null);
  assert.equal(pendingPanel({ ...source, hidden: false }, panel, heading), null);
  assert.equal(pendingPanel({ ...source, nextElementSibling: {} }, panel, heading), null);
  status.textContent = 'Processing approved for this run.';
  assert.equal(read(), null);
  status.textContent = 'Reading candidate status…';
  delete check.attrs['aria-disabled'];
  assert.equal(read(), null);
  check.attrs['aria-disabled'] = 'true';
  content.children.push(el('BUTTON', 'Prepare application'));
  assert.equal(read(), null);
});

test('one visible assessment binds the source, eligibility, matching disclosure and preparation control', () => {
  const { assessment, expires } = visibleReviewFixtures();
  const el = fixtureElement;
  const p = text => el('P', text);
  const details = el('DETAILS', '', el('SUMMARY', 'Comparison details'),
    p('Posting text: “Weekly hours: [value]”'), p('Unit: hours · Range separator: “ to ”'));
  details.open = false;
  details.attrs['data-comparison'] = 'hours';
  const criterion = el('LI', '', details);
  criterion.firstChild = { textContent: 'Weekly hours · required · 20 hours' };
  const matching = el('SECTION', '', el('H3', 'Matching criteria'), el('UL', '', criterion),
    p('Unknown required evidence: keep for review.'), p('Requirements: Requirements. Obligation markers: must.'),
    p('No confirmed contributions selected.'));
  const prepare = el('BUTTON', 'Prepare application');
  prepare.type = 'button';
  prepare.tabIndex = 0;
  prepare.attrs['aria-label'] = 'Prepare application · Rail assistant';
  const item = el('LI', '', el('STRONG', 'Rail assistant'), p('https://boards.greenhouse.io/example/jobs/1'),
    p('https://boards-api.greenhouse.io/v1/boards/example/jobs/1'), p('eligible'), p('eligible'), p('Rank 0'), prepare);
  const content = el('DIV', '', el('H3', 'Assessment complete'),
    p('Processing reads the listed sources and compares verified postings with the reviewed criteria.'),
    p('Authorization expires ' + new Date(expires * 1000).toUTCString()), el('OL', '', item), matching);
  assert.equal(assessment(content).prepare, prepare);
  for (const line of [...item.children, criterion.firstChild, ...details.children, ...matching.children.slice(2)]) {
    const text = line.textContent;
    line.textContent += ' changed';
    assert.equal(assessment(content), null);
    line.textContent = text;
  }
  prepare.attrs['aria-disabled'] = 'true';
  assert.equal(assessment(content), null);
  delete prepare.attrs['aria-disabled'];
  prepare.attrs['aria-label'] = 'Prepare application · Other';
  assert.equal(assessment(content), null);
  prepare.attrs['aria-label'] = 'Prepare application · Rail assistant';
  content.children.push(el('BUTTON', 'Approve candidate processing'));
  assert.equal(assessment(content), null);
});

test('original reply and unique atomic status stay on their exact decision and feedback owners', () => {
  const { originalReplyOwned } = visibleReviewFixtures();
  const status = fixtureElement('P', 'The first reply confirmed the search finished.');
  status.attrs.role = 'status'; status.attrs['aria-atomic'] = 'true';
  const decision = fixtureElement('DIV'); const feedback = fixtureElement('DIV');
  status.parentElement = decision;
  assert.equal(originalReplyOwned(status, decision, null, {feedback}), true);
  status.attrs['aria-atomic'] = 'false'; assert.equal(originalReplyOwned(status, decision, null, {feedback}), false);
  status.attrs['aria-atomic'] = 'true'; status.attrs.role = 'alert'; assert.equal(originalReplyOwned(status, decision, null, {feedback}), false);
  status.attrs.role = 'status';
  const reply = fixtureElement('P', status.textContent);
  status.parentElement = feedback; feedback.children.push(status);
  assert.equal(originalReplyOwned(status, decision, reply, {feedback}), true);
  reply.textContent = 'Other outcome'; assert.equal(originalReplyOwned(status, decision, reply, {feedback}), false);
  reply.textContent = 'The first reply confirmed the search finished.';
  feedback.children.push(fixtureElement('P')); assert.equal(originalReplyOwned(status, decision, reply, {feedback}), false);
  feedback.children.pop(); status.parentElement = fixtureElement('DIV');
  assert.equal(originalReplyOwned(status, decision, reply, {feedback}), false);
});


test('a lost initial response cannot borrow the successful run’s reply after the local count appears', () => {
  const { originalReplyOwned } = visibleReviewFixtures(true);
  const status = fixtureElement('P', 'Kareero could not confirm this run at first.');
  status.attrs.role = 'status';
  status.attrs['aria-atomic'] = 'true';
  const decision = fixtureElement('DIV');
  const feedback = fixtureElement('DIV');
  status.parentElement = decision;
  assert.equal(originalReplyOwned(status, decision, null, { feedback }), true);
  assert.equal(visibleReviewFixtures(false).originalReplyOwned(status, decision, null, { feedback }), false);
  const earlier = fixtureElement('P', status.textContent);
  status.textContent = '1 saved listing';
  status.parentElement = feedback;
  feedback.children.push(status);
  assert.equal(originalReplyOwned(status, decision, earlier, { feedback }), true);
  earlier.textContent = 'The first reply confirmed the search finished.';
  assert.equal(originalReplyOwned(status, decision, earlier, { feedback }), false);
});

test('check action requires its own ordered local explanation, feedback and result area', () => {
  const {checkSection, idMatches} = visibleReviewFixtures();
  const note=fixtureElement('P','Reads saved results on this device. No new search will run.'); note.id='due-search-check-description'; idMatches.push(note);
  const button=fixtureElement('BUTTON','Check this run'); button.type='button'; button.attrs['aria-describedby']=note.id;
  const feedback=fixtureElement('DIV'); const action=fixtureElement('DIV','',note,button,feedback);
  const title=fixtureElement('H2','Saved results for this run'); const evidence=fixtureElement('DIV');
  const area=fixtureElement('SECTION','',title,evidence); const wrapper=fixtureElement('DIV','',action,area); const review=fixtureElement('SECTION','',wrapper);
  note.nextElementSibling=button; button.nextElementSibling=feedback; feedback.nextElementSibling=null; action.nextElementSibling=area; title.nextElementSibling=evidence;
  button.parentElement=action; action.parentElement=wrapper;
  review.querySelectorAll = q => q === ':scope > .due-search-results' ? [wrapper] : q === 'button' ? [button] : [];
  wrapper.querySelectorAll = q => q === ':scope > .due-search-check' ? [action] : q.startsWith(':scope > section.') ? [area] : [];
  action.querySelectorAll = q => q.startsWith(':scope > p') ? [note] : q === ':scope > .due-search-check-feedback' ? [feedback] : [];
  area.querySelectorAll = q => q === ':scope > h2' ? [title] : q === ':scope > .due-search-recorded-evidence' ? [evidence] : [];
  assert.equal(checkSection(review)?.node,button);
  button.parentElement=wrapper; assert.equal(checkSection(review),null); button.parentElement=action;
  button.attrs['aria-describedby']='other'; assert.equal(checkSection(review),null); button.attrs['aria-describedby']=note.id;
  action.nextElementSibling=null; assert.equal(checkSection(review),null); action.nextElementSibling=area;
  idMatches.push(note); assert.equal(checkSection(review),null);
});
