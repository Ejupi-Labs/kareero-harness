import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { createContext, runInContext } from 'node:vm';

const source = readFileSync(new URL('./peer.js', import.meta.url), 'utf8');
const uuid = n => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const goalId = uuid(203), campaignId = uuid(201), assessmentId = uuid(202), draftId = uuid(209);
const scope = { version: 1, goalId, campaignId, assessmentId };
const goalInput = { input: { goalId } };
const context = { campaignId, assessmentId,
  selection: { goalId, vacancyId: '4'.repeat(64), postingIndex: 0, revision: '5'.repeat(64) } };
const candidate = 'manage_goal_packet_candidate', readDraft = 'read_campaign_cv_draft';
const present = 'present_campaign_cv_draft_export', save = 'save_campaign_cv_draft_export', check = 'check_campaign_cv_draft_export';
const docs = 'list_career_documents', packets = 'list_campaign_document_packets', facts = 'list_profile_facts', materials = 'list_campaign_materials';
const listen = 'plugin:event|listen', unlisten = 'plugin:event|unlisten', event = 'local-search-completed';
const clone = value => JSON.parse(JSON.stringify(value));

function peer(phase) {
  const box = createContext({ window: { wordVisitPhase: phase } });
  runInContext(source, box);
  const evaluate = script => runInContext(script, box);
  return {
    evaluate,
    inspect: () => clone(box.window.wordVisit.inspect()),
    async call(command, args) {
      return clone(await evaluate('window.__TAURI_INTERNALS__.invoke(' + JSON.stringify(command) + ', ' +
        JSON.stringify(args) + ')'));
    },
  };
}

async function start(fixture) {
  const { call, evaluate, inspect } = fixture;
  const { recentGoal } = await call('get_today');
  assert.deepEqual(recentGoal, { id: goalId, title: 'Review my application', createdAt: '2026-12-01T10:20:30.000Z' });
  const opened = await call('open_saved_goal_entry', { input: { id: goalId } });
  assert.deepEqual(opened, { goal: { id: goalId, title: 'Review my application', aim: null,
    createdAt: '2026-12-01T10:20:30.000Z' }, entry: null });
  const shortlist = await call('list_goal_campaign_shortlist', { goalId, includeRetainedPanta: true });
  assert.equal(shortlist.eligible[0].assessmentId, assessmentId);
  await call('get_goal_browser_listings', { goalId });
  await call('list_goal_manual_listings', { goalId, afterListingId: null });
  await call('list_goal_vacancies', goalInput);
  const handler = evaluate('window.__TAURI_INTERNALS__.transformCallback(() => {}, false)');
  assert.equal(await call(listen, { event, target: { kind: 'WebviewWindow', label: 'main' }, handler }), 51);
  await call('get_goal_search', goalInput);
  await call('return_to_goal_search', { goalId, command: { kind: 'read' } });
  if (inspect().phase === 'agent') {
    assert.equal((await call('get_goal_agent_session', goalInput)).goalId, goalId);
    assert.deepEqual(await call('get_goal_agent_choices', goalInput), { models: [], accounts: [] });
    evaluate('window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener("local-search-completed", 51)');
    await call(unlisten, { event, eventId: 51 });
  }
}

async function openDraft(fixture) {
  const { call, evaluate, inspect } = fixture;
  await start(fixture);
  const direct = inspect().phase === 'direct';
  const page = await call(candidate, { input: direct ? { ...scope, action: 'get' }
    : { version: 1, action: 'list', goalId, before: null } });
  const row = direct ? page : page.candidates[0];
  const adopted = await call(candidate, { input: { ...scope, action: 'adopt', candidateDigest: row.candidateDigest } });
  assert.deepEqual(adopted.selection, context.selection);
  await call(docs, { input: { before: null } });
  await call(packets, { input: { goalId, before: null } });
  assert.equal((await call(facts)).facts.length, 3);
  await call(docs, { input: { before: null } });
  await call(materials, { input: { goalId, before: null } });
  const probe = await evaluate('window.__TAURI_INTERNALS__.invoke(' + JSON.stringify(readDraft) + ', { input: { context: ' +
    JSON.stringify(context) + ', draftId: undefined } })');
  const draft = await call(readDraft, { input: { context, draftId } });
  assert.deepEqual(draft, clone(probe));
  assert.deepEqual(draft.review.draft.paragraphs.slice(1, 3).map(row => row.text),
    ['Checked stock.', 'Recorded each delivery before dispatch.']);
  assert.equal(draft.review.draft.authoredWording.edits[0].anchor.emittedOrdinal, 2);
  assert.equal(draft.head.ordinal, 2);
  assert.equal(draft.review.state, direct ? 'reviewed' : 'save_pending');
  assert.equal(draft.review.document, null);
  const { calls, draftReads, reviews, saves, checks, outcome, failed } = inspect();
  assert.deepEqual({ draftReads, reviews, saves, checks, outcome, failed },
    { draftReads: 2, reviews: 0, saves: 0, checks: 0, outcome: 'none', failed: false });
  assert.deepEqual(calls, ['get_today', 'open_saved_goal_entry', 'list_goal_campaign_shortlist',
    'get_goal_browser_listings', 'list_goal_manual_listings', 'list_goal_vacancies', listen,
    'get_goal_search', 'return_to_goal_search', ...(direct ? [] : ['get_goal_agent_session', 'get_goal_agent_choices', unlisten]),
    candidate, candidate, docs, packets, facts, docs, materials, readDraft, readDraft]);
  return { draft, input: { input: { ...draft.binding, revision: draft.head.operation } } };
}

test('one unknown Direct Save and one fresh Agent Check for the same authored operation', async () => {
  const producer = peer('direct');
  const { draft, input } = await openDraft(producer);
  const reviewed = await producer.call(present, input);
  assert.deepEqual(reviewed.review, draft.review);
  await assert.rejects(producer.call(save, input), reason => reason === 'write_outcome_unknown');
  const direct = producer.inspect();
  assert.deepEqual(direct.calls.slice(-2), [present, save]);
  assert.deepEqual([direct.reviews, direct.saves, direct.checks, direct.outcome, direct.failed],
    [1, 1, 0, 'save-unknown', false]);

  const consumer = peer('agent');
  const later = await openDraft(consumer);
  assert.deepEqual(later.input, input);
  const receipt = await consumer.call(check, later.input);
  assert.deepEqual(receipt, { binding: draft.binding, revision: draft.head.operation,
    origin: { kind: 'generated', review: draft.head.operation },
    document: { fileVersionId: uuid(851), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
      byteLength: 2310, contentDigest: draft.review.contentDigest, parentVersionId: null, duplicateOf: null } });
  const agent = consumer.inspect();
  assert.deepEqual(agent.identity, direct.identity);
  assert.deepEqual([agent.reviews, agent.saves, agent.checks, agent.outcome, agent.failed],
    [0, 0, 1, 'check-confirmed', false]);
});

test('wrong route, extra or crossed fields, missed Review and repeated decisions refuse', async () => {
  for (const [phase, command, alter] of [
    ['agent', present, input => input],
    ['agent', save, input => input],
    ['direct', check, input => input],
    ['direct', save, input => input],
    ['agent', check, ({ input }) => ({ input: { ...input, draftId: uuid(998) } })],
    ['agent', check, ({ input }) => ({ input: { ...input, revision: { ...input.revision, operationId: uuid(999) } } })],
    ['direct', present, ({ input }) => ({ input: { ...input, concealed: true } })],
  ]) {
    const fixture = peer(phase);
    const { input } = await openDraft(fixture);
    await assert.rejects(fixture.call(command, alter(input)), /word-peer-refused/u);
    const refused = fixture.inspect();
    assert.equal(refused.failed, true);
    assert.deepEqual([refused.reviews, refused.saves, refused.checks, refused.outcome], [0, 0, 0, 'none']);
    await assert.rejects(fixture.call(phase === 'agent' ? check : present, input), /word-peer-refused/u);
    assert.deepEqual(fixture.inspect(), refused);
  }
  for (const phase of ['direct', 'agent']) {
    const fixture = peer(phase);
    const { input } = await openDraft(fixture);
    const action = phase === 'direct' ? save : check;
    if (phase === 'direct') {
      await fixture.call(present, input);
      await assert.rejects(fixture.call(save, input), reason => reason === 'write_outcome_unknown');
    } else await fixture.call(check, input);
    await assert.rejects(fixture.call(action, input), /word-peer-refused/u);
    assert.equal(fixture.inspect().failed, true);
    assert.equal(fixture.inspect().calls.filter(command => command === action).length, 1);
  }
});

test('a different goal, skipped entry, invented background action or forged listener fails closed', async () => {
  const cases = [
    ['open_saved_goal_entry', { input: { id: uuid(999) } }, 'input'],
    [candidate, { input: { ...scope, action: 'get' } }, 'sequence'],
    ['update_goal_agent_session', goalInput, 'command'],
    [listen, { event, handler: 41, target: { kind: 'WebviewWindow', label: 'main' } }, 'event'],
  ];
  for (const [command, input, reason] of cases) {
    const fixture = peer('direct');
    await fixture.call('get_today');
    await assert.rejects(fixture.call(command, input), /word-peer-refused/u);
    assert.equal(fixture.inspect().firstRefusal, reason);
    assert.deepEqual(fixture.inspect().calls, ['get_today']);
  }
  assert.throws(() => peer('other'), /word-peer-bootstrap/u);
});

test('inspection exposes no mutable references or commands and keeps a bounded ledger', async () => {
  const fixture = peer('direct');
  const { input } = await openDraft(fixture);
  fixture.evaluate('window.wordVisit.inspect().calls.length = 0; window.wordVisit.inspect().identity.goalId = null;');
  const before = fixture.inspect();
  assert.equal(before.identity.goalId, goalId);
  assert.equal(before.calls.length, 18);
  assert.deepEqual(clone(fixture.evaluate('Object.keys(window.wordVisit)')), ['inspect']);
  await assert.rejects(fixture.call('request_file_or_contact', input), /word-peer-refused/u);
  const after = fixture.inspect();
  assert.equal(after.firstRefusal, 'command');
  assert.deepEqual(after.calls, before.calls);
});
