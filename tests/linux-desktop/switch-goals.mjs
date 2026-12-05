import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { lstatSync } from 'node:fs';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { setTimeout as pause } from 'node:timers/promises';
import { sameBinding } from './binding.mjs';
import { request } from './owner.mjs';

const original = {title: 'Environmental data internship', aim: 'Use Python to analyze water-quality data'};
const other = {title: 'Explore GIS internships', aim: 'Map transit routes with GIS'};
const listing = 'Water Quality Data Intern';
const action = name => '[data-action="' + name + '"]';
const search = name => '[data-search-action="' + name + '"]';
const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/;
const field = 'element-6066-11e4-a52e-4f735466cecf';

async function until(read, reason, ms = 10000) {
  const end = performance.now() + ms;
  do {
    const found = await read();
    if (found) return found;
    await pause(40);
  } while (performance.now() < end);
  throw Object.assign(new Error(reason), {code: reason});
}

function snapshot(profile, file, read) {
  const path = join(profile, file);
  const identity = () => {
    const stat = lstatSync(path, {bigint: true});
    assert.ok(stat.isFile() && stat.nlink === 1n && stat.uid === BigInt(process.getuid()));
    return String(stat.dev) + '/' + String(stat.ino);
  };
  const id = identity();
  const db = new DatabaseSync(path, {readOnly: true, allowExtension: false});
  try {
    db.exec('PRAGMA query_only=ON; BEGIN');
    const result = read(db);
    assert.equal(identity(), id);
    return {id, ...result};
  } finally { db.close(); }
}

function goals(profile) {
  return snapshot(profile, 'goals.sqlite3', db => ({
    rows: db.prepare('SELECT id,title,aim,created_at FROM goals ORDER BY created_at,id').all(),
  }));
}

export function ledger(profile) {
  return snapshot(profile, 'goal-search.sqlite3', db => ({
    rows: db.prepare('SELECT run_id,goal_id,review_id,request,entered_at,outcome FROM search_runs ORDER BY sequence').all(),
    events: db.prepare('SELECT run_id,kind,recorded_at FROM search_history ORDER BY run_id,position').all(),
    opportunities: db.prepare('SELECT source_ref,first_run FROM search_opportunities').all(),
  }));
}

// The before snapshot is taken after B is visibly bound. The after snapshot is taken
// before inspecting B again. A late navigation or a different run cannot qualify.
export function compareArrival(before, after, goal, firstView, lastView, timing) {
  assert.equal(before.id, after.id);
  assert.equal(before.rows.length, 1);
  assert.equal(after.rows.length, 1);
  assert.ok(['GOAL_HEADING','GOAL_CONTROL'].includes(firstView.focus));
  assert.equal(firstView.focus, lastView.focus);
  const pending = before.rows[0], saved = after.rows[0];
  assert.ok(uuid.test(pending.run_id) && uuid.test(pending.review_id) && pending.entered_at);
  assert.deepEqual({...saved, outcome: null}, {...pending});
  assert.equal(pending.goal_id, goal);
  assert.equal(pending.outcome, null);
  const review = JSON.parse(pending.request);
  assert.deepEqual(review, {goalId:goal, runId:pending.run_id, reviewId:pending.review_id,
    tool:'local_listing_fixture_v1', fixtureInput:original});
  const expected = ['authorized', 'dispatch_claimed', 'connector_entered'];
  assert.deepEqual(before.events.map(e => e.kind), expected);
  assert.deepEqual(after.events.map(e => e.kind), [...expected, 'outcome_saved']);
  assert.deepEqual(after.events.slice(0, 3), before.events);
  assert.ok(after.events.every(e => e.run_id === saved.run_id));
  assert.deepEqual(before.opportunities, []);
  assert.equal(after.opportunities.length, 1);
  assert.equal(after.opportunities[0].first_run, saved.run_id);
  const outcome = JSON.parse(saved.outcome);
  const evidence = {fixtureRef: 'Local listing fixture / Water Quality Data Intern', title: listing,
    observedAt: '2026-12-01T09:00:00Z',
    reasons: [{goal: original.title, source: 'This is an internship.'},
      {goal: original.aim, source: 'Use Python to analyze water sampling records.'}],
    location: null, pay: null};
  assert.equal(outcome.kind, 'match');
  assert.equal(outcome.resultCount, 1);
  assert.deepEqual(outcome.observation, evidence);
  assert.equal(after.opportunities[0].source_ref, evidence.fixtureRef);
  assert.ok(firstView.ready && lastView.ready && lastView.sameFocus);
  assert.equal(lastView.focusChanges, 0);
  assert.equal(lastView.windowBlurs, 0);
  assert.equal(lastView.visibilityChanges, 0);
  assert.ok(Number.isFinite(timing.watchMs) && timing.watchMs >= 800);
  assert.equal(lastView.announcements, 0);
  assert.equal(lastView.foreignResults, 0);
  const outcomeCompletedMs = Date.parse(outcome.completedAt);
  const savedEventMs = Date.parse(after.events.at(-1).recorded_at);
  assert.ok(firstView.time < outcomeCompletedMs && outcomeCompletedMs <= savedEventMs
    && savedEventMs <= timing.readAtMs && lastView.time - timing.readAtMs >= 800);
  return {entries: 1, emptyAtOtherGoal: true, savedAtOriginal: true, focusStable: true,
    focus: lastView.focus, postCommitWatchMs: timing.watchMs, windowBlurs: 0, visibilityChanges: 0, rendererDelivery: 'NOT_OBSERVED',
    foreignAnnouncements: 0, foreignResults: 0, beforeMs: firstView.time, outcomeCompletedMs, savedEventMs, savedReadMs: timing.readAtMs, afterMs: lastView.time};
}

// Runs in the visible WebKit document. No DOM node, focus, network or button is changed.
export function viewOfOther(title, aim, mark) {
  const detail = document.querySelector('.detail');
  const current = document.activeElement;
  const live = document.querySelector('[role="status"][aria-live="polite"]');
  const heading = detail?.querySelector('h1');
  const sel = detail?.querySelector('.goal-search');
  const ready = Boolean(document.hasFocus() && document.visibilityState === 'visible' && heading?.getClientRects().length && heading.innerText === title
    && detail.querySelector('.goal-aim')?.innerText === aim && sel?.querySelector('[data-search-action="open"]')
    && !sel.innerText.includes('Water Quality Data Intern') && !sel.querySelector('[data-run]')
    && detail.contains(current) && live && !live.textContent.trim());
  const key = '__goalSwitchObservation';
  if (!ready) return {ready: false};
  if (mark && !window[key]) {
    const recorded = {current, detail, live, windowBlurs: 0, visibilityChanges: 0, focusChanges: 0, announcements: 0, foreignResults: 0};
    const content = record => [record.oldValue, record.target.nodeValue,
      ...Array.from(record.addedNodes, n => n.textContent), ...Array.from(record.removedNodes, n => n.textContent)];
    recorded.liveChanges = records => { for (const change of records)
      if (content(change).some(s => s?.trim())) recorded.announcements++; };
    recorded.searchChanges = records => { for (const change of records)
      if (content(change).some(s => s?.includes('Water Quality Data Intern'))) recorded.foreignResults++; };
    recorded.observer = new MutationObserver(recorded.liveChanges);
    recorded.search = new MutationObserver(recorded.searchChanges);
    recorded.search.observe(detail, {childList:true, characterData:true, characterDataOldValue:true, subtree:true});
    recorded.observer.observe(live, {childList:true, characterData:true, characterDataOldValue:true, subtree:true});
    recorded.onFocus = event => { if (event.target !== current) recorded.focusChanges++; };
    document.addEventListener('focusin', recorded.onFocus, true);
    window.addEventListener('blur', () => { recorded.windowBlurs++; });
    document.addEventListener('visibilitychange', () => { recorded.visibilityChanges++; });
    current.addEventListener('focusout', () => { recorded.focusChanges++; });
    window[key] = recorded;
  }
  const recorded = window[key];
  if (!recorded || recorded.live !== live || recorded.detail !== detail) return {ready: false};
  recorded.liveChanges(recorded.observer.takeRecords());
  recorded.searchChanges(recorded.search.takeRecords());
  const focus = current === heading ? 'GOAL_HEADING' : 'GOAL_CONTROL';
  return {ready, sameFocus: current === recorded.current, focus, time: Date.now(),
    windowBlurs: recorded.windowBlurs, visibilityChanges: recorded.visibilityChanges,
    focusChanges: recorded.focusChanges, announcements: recorded.announcements, foreignResults: recorded.foreignResults};
}

export async function readSavedResult(element) {
  await element('.goal-search h3', listing);
  await element('.goal-search time[datetime="2026-12-01T09:00:00Z"]', '1 December 2026, 09:00 UTC');
  for (const label of ['Sample listing \u00b7 Reference: Local listing fixture / Water Quality Data Intern','Location: Unknown','Pay: Unknown','Saved on this device.','This is an internship.','Use Python to analyze water sampling records.'])
    await element('.goal-search p', label);
}

export async function runGoalSwitch(context) {
  const {launch, current, stage, network, click, interact, element, close, result} = context;
  const first = await stage('first-window', async () => {
    const bound = await launch();
    await network('first-window');
    await element('h1', 'Today');
    return bound;
  });
  const prepared = await stage('create-both-goals', async () => {
    for (const goal of [original, other]) {
      await click(action('create'));
      await interact('#goal-title', null, goal.title);
      await interact('#goal-aim', null, goal.aim);
      await click('[data-focus="save"]');
      await element(action('open-saved'));
      await click(action('back-editor'));
      await element('.saved-goal h3', goal.title);
    }
    const pair = goals(current().profile);
    assert.equal(pair.rows.length, 2);
    for (const [i, goal] of [original, other].entries()) {
      assert.ok(uuid.test(pair.rows[i].id));
      assert.equal(pair.rows[i].title, goal.title);
      assert.equal(pair.rows[i].aim, goal.aim);
    }
    assert.notEqual(pair.rows[0].id, pair.rows[1].id);
    return pair;
  });
  const goal = prepared.rows[0].id;
  const earlier = '[data-goal-id="' + goal + '"]';
  async function visitEarlier(keyboard) {
    await element('.saved-goal h3', other.title);
    const toggle = action('toggle-earlier-goals');
    const {session} = current();
    async function key(value) {
      await session.input([{type: 'key', id: 'goal-navigation', actions:
        [{type: 'keyDown', value}, {type: 'keyUp', value}]}]);
    }
    async function activate(selector) {
      if (!keyboard) return click(selector);
      await element(selector);
      for (let i = 0; i < 48; i++) {
        if (await session.observeRenderer('return document.hasFocus() && document.activeElement === document.querySelector(arguments[0])', [selector])) {
          await key('\uE007');
          return;
        }
        await key('\uE004');
      }
      throw new Error('EARLIER_GOAL_KEYBOARD_UNAVAILABLE');
    }
    if (!await session.observeRenderer('return document.querySelector(arguments[0])?.getAttribute("aria-expanded") === "true"', [toggle]))
      await activate(toggle);
    await activate(earlier);
    await element('h1', original.title);
    await element('.goal-aim', original.aim);
  }
  await stage('review-original', async () => {
    await visitEarlier(false);
    await click(search('open'));
    await interact('#search-brief', null, 'near campus');
    await click(search('prepare'));
    await click(search('open-location'));
    await element('.goal-search h2', 'Review search');
    await element('.goal-search h3', original.title);
    await network('before-run');
    assert.equal(ledger(current().profile).rows.length, 0);
  });
  const saved = await stage('switch-during-entry', async () => {
    const {session, profile, port} = current();
    const before = await session.bind();
    const base = '/session/' + encodeURIComponent(before.sessionId);
    const origin = await session.observeRenderer('return performance.timeOrigin');
    // Keep this short sequence on the same bound session and original document.
    // The full owner is rechecked on both sides, including immediately after B is reached.
    const execute = async (script, args=[]) => request(port, 'POST', base + '/execute/sync', {
      script: 'if (performance.timeOrigin !== arguments[0]) throw Error("DOCUMENT_CHANGED");' + script, args: [origin, ...args]});
    async function press(selector, label, expectedHeading) {
      const id = await until(async () => (await execute(
        'const nodes=[...document.querySelectorAll(arguments[1])].filter(e => e.getClientRects().length && !e.disabled && e.getAttribute("aria-disabled") !== "true" && e.innerText.trim() === arguments[2]);' +
        'return document.hasFocus() && document.querySelector("main h1")?.innerText === arguments[3] && nodes.length === 1 ? nodes[0]:null;',
        [selector,label,expectedHeading]))?.[field], 'NAVIGATION_CONTROL_UNAVAILABLE');
      await request(port, 'POST', base + '/element/' + encodeURIComponent(id) + '/click', {});
    }
    const trace = result.switchProgress = {rendererDelivery:'NOT_OBSERVED', fullBracket:'UNCONFIRMED'};
    await press(search('run'), 'Run search', original.title);
    const entered = await until(() => {
      const state = ledger(profile);
      return state.events.some(e => e.kind === 'connector_entered') && state;
    }, 'ENTRY_UNAVAILABLE');
    assert.equal(entered.rows[0].goal_id, goal);
    assert.equal(entered.rows[0].outcome, null);
    trace.enteredWhilePending = true;
    await press(action('back-detail'), 'Back to Today', original.title);
    await press(action('open-recent'), 'Open goal', 'Today');
    trace.recentGoalActivated = true;
    const readView = mark => execute('return (' + viewOfOther.toString() + ')(arguments[1],arguments[2],arguments[3]);', [other.title, other.aim, mark]);
    const b = await until(async () => {const view = await readView(true);return view.ready && view;}, 'OTHER_GOAL_UNAVAILABLE');
    const pending = ledger(profile);
    trace.otherViewMs = b.time;
    trace.pendingAtOtherGoal = pending.rows[0]?.outcome === null;
    if (!trace.pendingAtOtherGoal) throw Object.assign(new Error('OTHER_GOAL_REACHED_LATE'), {code:'OTHER_GOAL_REACHED_LATE'});
    assert.deepEqual(pending, entered);
    assert.ok(sameBinding(before, await session.bind()));
    const done = await until(() => {const s=ledger(profile);return s.rows[0]?.outcome && s;}, 'MATCH_UNAVAILABLE', 16000);
    const observedCommit = performance.now();
    const savedReadMs = Date.now();
    trace.commitObserved = true;
    const atCommit = await readView(false);
    if (!atCommit.ready) throw Object.assign(new Error('OTHER_GOAL_LOST'), {code:'OTHER_GOAL_LOST'});
    await pause(900); // Leave B untouched beyond one ordinary result-check interval.
    const last = await readView(false);
    const postCommitWatchMs = Math.floor(performance.now() - observedCommit);
    trace.postCommitWatchMs = postCommitWatchMs;
    assert.ok(sameBinding(before, await session.bind()));
    result.switch = compareArrival(pending, done, goal, b, last, {watchMs:postCommitWatchMs,readAtMs:savedReadMs});
    trace.fullBracket = 'OBSERVED';
    return done;
  });
  async function readOriginal() {
    await visitEarlier(true);
    await readSavedResult(element);
    assert.deepEqual(ledger(current().profile), saved);
    assert.deepEqual(goals(current().profile), prepared);
  }
  await stage('read-original', async () => { await click(action('back-detail')); await readOriginal(); });
  await stage('first-normal-close', close);
  await stage('cold-window', async () => {
    const cold = await launch();
    assert.notEqual(first.appPid, cold.appPid);
    assert.notEqual(first.sessionId, cold.sessionId);
    assert.equal(first.profileId, cold.profileId);
    assert.equal(first.appSha256, cold.appSha256);
    await network('cold-window');
  });
  await stage('cold-original', async () => { await readOriginal(); await network('cold-readback'); });
  await stage('second-normal-close', close);
  result.recordSha256 = createHash('sha256').update(JSON.stringify(saved)).digest('hex');
}
