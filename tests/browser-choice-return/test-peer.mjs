import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { createContext, runInContext } from 'node:vm';

const source = readFileSync(new URL('./peer.js', import.meta.url), 'utf8');
const uuid = value => `00000000-0000-4000-8000-${String(value).padStart(12, '0')}`;
const goalId = uuid(601), otherId = uuid(602);
const vacancyId = ['browser', uuid(610), uuid(611), 'a'.repeat(64)].join(':');
const scope = { goalId, vacancyId };
const goal = { input: { goalId } };

function peer(changed, timers = { setTimeout, clearTimeout }) {
  const box = createContext({ window: { compareChangedSummary: changed }, ...timers });
  runInContext(source, box);
  const control = box.window.choiceVisit;
  const inspect = () => JSON.parse(JSON.stringify(control.inspect()));
  const invoke = async (command, args) => JSON.parse(JSON.stringify(await runInContext(
    `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args) ?? 'undefined'})`, box,
  )));
  return { box, control, inspect, invoke };
}

async function start(fixture) {
  const { recentGoal } = await fixture.invoke('get_today');
  assert.equal(recentGoal.id, goalId);
  assert.match(recentGoal.createdAt, /\.\d+Z$/u);
  const earlier = await fixture.invoke('list_saved_goals', { input: {} });
  assert.equal(earlier.goals[0].id, otherId);
  assert.notEqual(earlier.goals[0].title, recentGoal.title);
  assert.deepEqual(await fixture.invoke('open_saved_goal_entry', { input: { id: goalId } }),
    { goal: { ...recentGoal, aim: null }, entry: null });
  const browser = await fixture.invoke('get_goal_browser_listings', { goalId });
  assert.equal(browser.length, 2);
  assert.equal(browser[0].payload.title, browser[1].payload.title);
  assert.notEqual(browser[0].commitReceiptId, browser[1].commitReceiptId);
  const original = await fixture.invoke('get_goal_agent_session', goal);
  const packet = await fixture.invoke('get_packet_context', { input: scope });
  assert.deepEqual(packet.history.map(item => item.version), [2, 1]);
  const first = await fixture.invoke('get_application_packet', { input: { ...scope, operationId: uuid(670) } });
  const second = await fixture.invoke('get_application_packet', { input: { ...scope, operationId: uuid(671) } });
  assert.notEqual(first.operation.digest, second.operation.digest);
  assert.notEqual(first.reviewed.draft.narrative, second.reviewed.draft.narrative);
  assert.equal(second.reviewed.source.goalId, goalId);
  assert.deepEqual(fixture.inspect().openedVersions, [1, 2]);
  return original;
}

const update = revision => ({ input: { goalId, expectedRevision: revision, requestId: uuid(990),
  action: { kind: 'use_reviewed_packet', vacancyId, packetOperationId: uuid(671) } } });

test('changed-summary recovery releases only the newer reply first', async () => {
  const fixture = peer(true);
  const original = await start(fixture);
  const earlier = fixture.invoke('get_goal_agent_session', goal);
  const current = fixture.invoke('get_goal_agent_session', goal);
  assert.equal(fixture.inspect().currentPending, true);
  assert.equal(fixture.inspect().earlierPending, true);
  assert.equal(fixture.control.releaseCurrent(), true);
  const replacement = await current;
  assert.equal(replacement.revision, original.revision + 1);
  assert.equal(replacement.context.selectedVacancyId, original.context.selectedVacancyId);
  assert.notEqual(replacement.context.selectedVacancy.employer, original.context.selectedVacancy.employer);
  assert.equal(replacement.packet, null);
  assert.equal(fixture.control.releaseEarlier(), true);
  assert.deepEqual(await earlier, original);
  assert.deepEqual(await fixture.invoke('get_goal_agent_session', goal), replacement);
  assert.equal(fixture.inspect().secondReturn, true);
  assert.equal(fixture.inspect().updateCount, 0);
  assert.equal(fixture.inspect().failed, false);
});

test('one exact unchanged selection is retained and a duplicate refuses', async () => {
  const fixture = peer(false);
  const original = await start(fixture);
  const earlier = fixture.invoke('get_goal_agent_session', goal);
  const current = fixture.invoke('get_goal_agent_session', goal);
  assert.equal(fixture.control.releaseCurrent(), true);
  assert.deepEqual(await current, original);
  const saved = await fixture.invoke('update_goal_agent_session', update(original.revision));
  assert.equal(saved.packet.version, 2);
  assert.equal(saved.packet.operationId, uuid(671));
  assert.equal(saved.revision, original.revision + 1);
  assert.equal(fixture.control.releaseEarlier(), true);
  assert.deepEqual(await earlier, original);
  assert.deepEqual(await fixture.invoke('get_goal_agent_session', goal), saved);
  assert.equal(fixture.inspect().updateCount, 1);
  await assert.rejects(fixture.invoke('update_goal_agent_session', update(saved.revision)), /choice-peer-refused/u);
  assert.equal(fixture.inspect().updateCount, 1);
  assert.equal(fixture.inspect().firstRefusal, 'update');
});

test('a same-identity stale comparison may record only the exact old packet choice', async () => {
  for (const bad of [false, true]) {
    const fixture = peer(true);
    const original = await start(fixture);
    const earlier = fixture.invoke('get_goal_agent_session', goal);
    const current = fixture.invoke('get_goal_agent_session', goal);
    fixture.control.releaseCurrent();
    const replacement = await current;
    fixture.control.releaseEarlier();
    await earlier;
    const request = update(replacement.revision);
    if (bad) {
      request.input.action.packetOperationId = uuid(670);
      await assert.rejects(fixture.invoke('update_goal_agent_session', request), /choice-peer-refused/u);
      assert.equal(fixture.inspect().updateCount, 0);
    } else {
      const result = await fixture.invoke('update_goal_agent_session', request);
      assert.notEqual(replacement.context.selectedVacancy.employer, original.context.selectedVacancy.employer);
      assert.deepEqual(result.context.selectedVacancy, original.context.selectedVacancy);
      assert.deepEqual(result.vacancies, replacement.vacancies);
      assert.equal(result.packet.version, 2);
      assert.equal(fixture.inspect().updateCount, 1);
    }
  }
});

test('rejects unknown requests, wrong goals, malformed input and release order without raw details', async () => {
  const fixtures = [
    ['unrelated_data', { token: 'private' }, 'command'],
    ['get_today', { extra: 'private' }, 'request'],
    ['open_saved_goal_entry', { input: { id: otherId } }, 'sequence'],
  ];
  for (const [command, args, reason] of fixtures) {
    const fixture = peer(false);
    await assert.rejects(fixture.invoke(command, args), /choice-peer-refused/u);
    assert.equal(fixture.inspect().firstRefusal, reason);
    assert.equal(JSON.stringify(fixture.inspect()).includes('private'), false);
  }
  const fixture = peer(false);
  assert.equal(fixture.control.releaseEarlier(), false);
  assert.equal(fixture.inspect().firstRefusal, 'release');
  await assert.rejects(fixture.invoke('get_today'), /choice-peer-refused/u);
});

test('ordinary goal detail uses the exact production shortlist and event envelopes', async () => {
  const fixture = peer(false);
  await fixture.invoke('get_today', {});
  await fixture.invoke('open_saved_goal_entry', { input: { id: goalId } });
  assert.deepEqual(await fixture.invoke('list_goal_campaign_shortlist', { goalId, includeRetainedPanta: true }),
    { goalId, eligible: [], otherDecisions: [], retainedPanta: { unavailable: false, rows: [] } });
  const handler = runInContext('window.__TAURI_INTERNALS__.transformCallback(() => {})', fixture.box);
  const event = 'local-search-completed';
  const eventId = await fixture.invoke('plugin:event|listen', { event, target: { kind: 'WebviewWindow', label: 'main' }, handler });
  runInContext(`window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener('${event}', ${eventId})`, fixture.box);
  assert.equal(await fixture.invoke('plugin:event|unlisten', { event, eventId }), null);
  await assert.rejects(fixture.invoke('list_goal_campaign_shortlist', { goalId }), /choice-peer-refused/u);
  assert.equal(fixture.inspect().firstRefusal, 'request');
});

test('both unanswered replies retire at the original session limit', async () => {
  const timers = new Map();
  let next = 0;
  const fixture = peer(true, {
    setTimeout(callback, timeout) {
      assert.equal(timeout, 10_000);
      timers.set(++next, callback);
      return next;
    },
    clearTimeout(id) { timers.delete(id); },
  });
  await start(fixture);
  const old = assert.rejects(fixture.invoke('get_goal_agent_session', goal), /choice-peer-refused/u);
  const fresh = assert.rejects(fixture.invoke('get_goal_agent_session', goal), /choice-peer-refused/u);
  assert.equal(timers.size, 2);
  timers.get(1)();
  await Promise.all([old, fresh]);
  assert.equal(timers.size, 0);
  assert.equal(fixture.inspect().firstRefusal, 'timeout');
  assert.equal(fixture.control.releaseCurrent(), false);
  assert.equal(fixture.control.releaseEarlier(), false);
  assert.equal(fixture.inspect().updateCount, 0);
});
