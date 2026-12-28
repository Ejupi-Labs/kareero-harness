// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { createBrowserInbox } from './browser-listings';
import { browserVacancy, capturedApplicationPeer, goal as packetGoal, version2 } from './captured-application.test-fixture';
import { mountApp } from './main';
import { nativeVerifiedOpenings } from './native-verified-openings';
import { RetainedSearchEntry } from './retained-search-entry';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import { mountVerifiedOpeningAssessment, mountVerifiedOpeningHistory, type OriginalAssessment, type VerifiedAssessmentEntry, type VerifiedAssessmentReceipt } from './verified-opening-assessment';
import type { MatchingPlan } from './campaign-matching';
import { VerifiedOpeningEntryUnavailable, type VerifiedOpeningReader } from './verified-openings';
import type { Fact } from './local-profile-facts';

const goal = { id: '10d08edf-92aa-43e9-97de-41d4d370e1d3', title: 'Electrical engineering', aim: null, createdAt: '2026-03-05T12:00:00Z' };
const reference = '9'.repeat(64);
const source = {
  identity: { authority: 'greenhouse', tenant: 'example-circuits', postingId: '4201' },
  verificationId: '4bfde9d2-8b2f-4f15-9c80-890defeb3694', observedAt: 1760700000,
  responseSha256: 'a'.repeat(64), contentSha256: 'b'.repeat(64), textSha256: '3'.repeat(64),
  sourceUrl: 'https://example.test/jobs/4201', apiUrl: 'https://example.test/api/jobs/4201',
  title: 'Firmware engineer', text: 'Validation experience required.',
};
const fact: Fact = { id: '53c51b64-2593-4957-b4b2-605d9ea957f7', revision: '1441ef50-7937-43ce-b573-cf9975d87b6e',
  kind: 'employment', contribution: 'One year of validation.', source: 'Confirmed work history', confirmedAt: goal.createdAt };
const selected = { id: fact.id, revision: fact.revision };
const criteria: MatchingPlan = {
  criteria: [{ key: 'validation', mode: 'required', label: 'Validation experience',
    rule: { kind: 'employer', clauses: [], factPhrases: [], factExhaustive: false, values: { kind: 'number', unit: 'years', rangeSeparator: null } } }],
  selectedFacts: [selected], unknownEvidence: 'ask', coverage: { headings: [], obligationMarkers: [], contextSentences: [], noRequirementsSentences: [] },
};
const first = '2e876851-b29a-45d7-884a-281d0afb4084', second = 'c7369996-238f-4c33-9efb-194fec957f98';
const ids = [first, second];
function entry() {
  let round = 0;
  const review = vi.fn<VerifiedAssessmentEntry['review']>().mockImplementation(async (reference, completeness) => ({
    receipt: { review: { version: 1, operationId: ids[round++], contextId: second, contextRevision: 1, completeness, reference },
      reviewDigest: 'a'.repeat(64), observation: source, criteria }, facts: [fact],
  }));
  const assess = vi.fn<VerifiedAssessmentEntry['assess']>();
  const check = vi.fn<VerifiedAssessmentEntry['check']>();
  return { review, assess, check, unsearched: [{ name: 'Swiss embedded-systems jobs board', relevance: 'Specialist firmware roles.' }] };
}
function result(request: OriginalAssessment['request']): VerifiedAssessmentReceipt {
  return { digest: 'c'.repeat(64), decision: { kind: 'public_opening_assessment', goalId: goal.id, actor: 'person',
    request, observation: { ...source }, assessment: { assessmentId: request.review.operationId, binding: { goalId: goal.id,
      operationId: request.review.operationId, contextId: second, contextRevision: 1, verificationId: source.verificationId },
      status: 'needs_review', plan: criteria, findings: [{ key: 'validation', mode: 'required',
        finding: { criterion: 'Validation experience', expected: 'Three years', observed: fact.contribution,
          origin: 'Verified official observation', quote: null, outcome: 'unknown', reason: 'Confirm the complete experience.', followUp: 'Are there other contributions?' },
        citations: [{ kind: 'profile', quote: fact.contribution, fact: selected }] }], unresolvedCitations: [],
    } } };
}
const flush = async () => { await Promise.resolve(); await Promise.resolve(); };
const find = (host: HTMLElement, label: string) => Array.from(host.querySelectorAll('button')).find(b => b.textContent === label)!;
function mount(service = entry(), originals = new Map<string, OriginalAssessment>()) {
  const panel = document.createElement('section');
  document.body.append(panel);
  let live = true;
  mountVerifiedOpeningAssessment(panel, goal, reference, source, service, originals, () => live);
  return { panel, service, originals, leave: () => { live = false; } };
}
afterEach(() => document.body.replaceChildren());

it('shows destination evidence and records completeness only through an explicit new review', async () => {
  const { panel, service } = mount();
  service.assess.mockImplementation(async request => result(request));
  await flush();
  expect(panel.textContent).toContain(fact.contribution);
  expect(panel.textContent).toContain(selected.revision);
  expect(panel.textContent).toContain('Swiss embedded-systems jobs board · Not searched');
  expect(service.review.mock.calls).toEqual([[reference, []]]);
  expect(service.assess).not.toHaveBeenCalled();
  find(panel, 'Confirm these facts cover all my relevant experience for Validation experience').click();
  await flush();
  expect(service.review.mock.calls[1]).toEqual([reference, [{ criterion: 'validation', selectedFacts: [selected] }]]);
  const save = find(panel, 'Assess for Electrical engineering');
  save.focus(); save.click(); await flush();
  expect(service.assess).toHaveBeenCalledTimes(1);
  expect(service.assess.mock.calls[0][0].review.operationId).toBe(second);
  expect(document.activeElement?.textContent).toBe('Requirements and evidence for Electrical engineering');
  expect(panel.textContent).toContain('Are there other contributions?');
  expect(panel.textContent).toContain('Fact revision ' + selected.revision);
});

it('checks the exact earlier request after a lost reply and never issues a replacement assessment', async () => {
  const { panel, service, originals, leave } = mount();
  service.assess.mockRejectedValue('write_outcome_unknown');
  service.check.mockResolvedValueOnce(null).mockImplementation(async request => result(request));
  await flush();
  const save = find(panel, 'Assess for Electrical engineering');
  save.focus(); save.click(); await flush();
  expect(document.activeElement?.textContent).toBe('Check this assessment');
  const original = service.assess.mock.calls[0][0];
  find(panel, 'Check this assessment').click(); await flush();
  expect(panel.textContent).toContain('original assessment is unconfirmed');
  leave(); panel.remove();
  const restored = mount(service, originals);
  find(restored.panel, 'Check this assessment').click(); await flush();
  expect(service.check.mock.calls.map(([r]) => r)).toEqual([original, original]);
  expect(service.review).toHaveBeenCalledTimes(1);
  expect(service.assess).toHaveBeenCalledTimes(1);
  expect(restored.panel.textContent).toContain('Saved assessment for Electrical engineering');
});

it('requires a new deliberate review when the native commit held changed evidence', async () => {
  const { panel, service } = mount();
  service.assess.mockRejectedValue('stale_evidence');
  await flush();
  find(panel, 'Assess for Electrical engineering').click(); await flush();
  expect(panel.textContent).toContain('reviewed evidence changed');
  expect(find(panel, 'Assess for Electrical engineering')).toBeUndefined();
  find(panel, 'Review current assessment evidence').click(); await flush();
  expect(service.review).toHaveBeenCalledTimes(2);
  expect(service.assess).toHaveBeenCalledTimes(1);
  expect(find(panel, 'Assess for Electrical engineering')).toBeDefined();
});

it('withholds a crossed result without disclosing its evidence and preserves later focus', async () => {
  const { panel, service } = mount();
  let resolve!: (value: VerifiedAssessmentReceipt) => void;
  service.assess.mockImplementation(() => new Promise(done => { resolve = done; }));
  await flush();
  const later = document.createElement('input'); document.body.append(later);
  const save = find(panel, 'Assess for Electrical engineering'); save.focus(); save.click(); later.focus();
  const crossed = result(service.assess.mock.calls[0][0]);
  crossed.decision.goalId = first;
  crossed.decision.assessment.findings[0].finding.reason = 'Wrong goal detail';
  resolve(crossed); await flush();
  expect(document.activeElement).toBe(later);
  expect(panel.textContent).not.toContain('Wrong goal detail');
  expect(find(panel, 'Check this assessment')).toBeDefined();
});

function mountedGoal(readerForEntry: (goal: { id: string }, surface: 'direct' | 'agent') => VerifiedOpeningReader) {
  const host = document.createElement('main'); document.body.append(host);
  const app = mountApp(host, { entrance: false, verifiedOpenings: readerForEntry,
    adapter: { today: async () => ({ ok: true, value: goal }), listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
      get: async () => ({ ok: true, value: goal }), create: async () => { throw new Error('Unexpected goal creation'); } },
    agentAdapter: createAgentAdapter(async name => {
      if (name !== 'get_goal_agent_session') throw new Error('Unexpected Agent mutation');
      return { goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null },
        plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
    }), readAgentChoices: async () => ({ models: [], accounts: [] }) });
  async function ready() { for (let i = 0; i < 15; i++) await Promise.resolve(); }
  function click(text: string) { const control = find(host, text); expect(control).toBeDefined(); control.focus(); control.click(); }
  async function openShelf(surface: 'direct' | 'agent', heldEntry = false) {
    await ready();
    host.querySelector<HTMLButtonElement>('[data-action=open-recent]')!.click(); await ready();
    if (surface === 'agent') { click('Open agent session'); await ready(); click('Choose a source'); }
    const entry = find(host, 'Previously verified openings');
    entry.focus();
    if (heldEntry) entry.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
    entry.click(); await ready();
  }
  return { host, app, click, ready, openShelf };
}

function personalFixture() {
  const confirmed = { ...fact, confirmedAt: '2026-03-05T12:00:00.000Z' };
  const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
  const review = vi.fn(async (_reference: string, plan: MatchingPlan, completeness: OriginalAssessment['request']['review']['completeness']) => ({
    receipt: { review: { version: 1, operationId: first, contextId: second, contextRevision: 1, reference, completeness },
      reviewDigest: 'a'.repeat(64), observation: source, criteria: structuredClone(plan) },
    facts: plan.selectedFacts.length ? [confirmed] : [],
  }));
  const facts = vi.fn(async (_reference: string) => [confirmed]);
  const retire = vi.fn(async (_original: OriginalAssessment['request']) => {});
  const assess = vi.fn(async (request: OriginalAssessment['request']) => {
    const saved = result(request);
    saved.decision.assessment.plan = review.mock.calls.at(-1)![1];
    saved.decision.personal = { assessedAt: source.observedAt + 1, facts: saved.decision.assessment.plan.selectedFacts.length ? [confirmed] : [] };
    return saved;
  });
  const check = vi.fn(async (_request: OriginalAssessment['request']): Promise<VerifiedAssessmentReceipt | null> => null);
  const personalAssessment = { facts, review, retire, assess, check, unsearched: [] };
  const reader = { search: async () => ({ openings: [opening], next: null, unavailableSources: [] }),
    preview: async () => ({ status: 'available' as const, opening, observation: source }), personalAssessment };
  return { reader, personalAssessment };
}

function enterLocalCriterion(host: HTMLElement) {
  const type = host.querySelector<HTMLSelectElement>('#matching-type-0')!;
  expect(type).toBeTruthy();
  type.value = 'title'; type.dispatchEvent(new Event('change', { bubbles: true }));
  const label = [...host.querySelectorAll('label')].find(row => row.textContent?.includes('Accepted values'))!;
  const input = label.querySelector('input')!;
  input.value = 'Firmware engineer'; input.dispatchEvent(new Event('input', { bubbles: true }));
}

it.each(['direct', 'agent'] as const)('uses only deliberately authored local assessment choices from the %s parent', async surface => {
  const { reader, personalAssessment: service } = personalFixture();
  const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
  try {
    await openShelf(surface); click('Review opening'); await ready();
    expect(host.textContent).toContain(source.text);
    expect(service.facts).not.toHaveBeenCalled(); expect(service.review).not.toHaveBeenCalled(); expect(service.assess).not.toHaveBeenCalled();
    click('Review for this goal'); await ready();
    expect(host.querySelector('#interpretation-policy')).toBeNull();
    expect(service.facts).not.toHaveBeenCalled(); expect(service.review).not.toHaveBeenCalled();
    enterLocalCriterion(host);
    click('Use Career profile'); await ready(); expect(service.facts).toHaveBeenCalledExactlyOnceWith(reference);
    const choice = [...host.querySelectorAll('label')].find(row => row.textContent?.includes(fact.contribution))!.querySelector('input')!;
    expect(choice.checked).toBe(false); choice.click();
    expect(service.review).not.toHaveBeenCalled(); expect(service.assess).not.toHaveBeenCalled();
    click('Review assessment'); await ready();
    const [openingReference, plan, completeness] = service.review.mock.calls[0];
    expect(openingReference).toBe(reference); expect(plan.selectedFacts).toEqual([selected]);
    expect(plan.criteria[0].rule).toMatchObject({ kind: 'metadata', field: 'title', accepted: 'Firmware engineer' });
    expect(plan.semantic).toBeUndefined(); expect(completeness).toEqual([]);
    expect(host.textContent).toContain(fact.contribution); expect(host.textContent).toContain(selected.revision);
    expect(service.assess).not.toHaveBeenCalled();
    click('Assess for Electrical engineering'); await ready();
    expect(service.assess).toHaveBeenCalledTimes(1); expect(host.textContent).toContain('Saved assessment for Electrical engineering');
  } finally { app.dispose(); }
});

it('retires the exact personal review on revision and does not restore a later reply after leaving the source', async () => {
  const { reader, personalAssessment: service } = personalFixture();
  const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
  try {
    await openShelf('direct'); click('Review opening'); await ready(); click('Review for this goal');
    enterLocalCriterion(host); click('Review assessment'); await ready();
    const firstReview = await service.review.mock.results[0].value;
    click('Revise assessment'); await ready();
    expect(service.retire).toHaveBeenCalledExactlyOnceWith({ review: firstReview.receipt.review, reviewDigest: firstReview.receipt.reviewDigest });
    expect(find(host, 'Assess for Electrical engineering')).toBeUndefined();
    let finish!: (value: typeof firstReview) => void;
    service.review.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    click('Review assessment'); click('Back to search results'); await ready();
    const late = structuredClone(firstReview); late.receipt.review.operationId = second;
    finish(late); await ready();
    expect(service.retire).toHaveBeenLastCalledWith({ review: late.receipt.review, reviewDigest: late.receipt.reviewDigest });
    expect(service.assess).not.toHaveBeenCalled(); expect(host.querySelector('.verified-opening-search')?.closest('[hidden]')).toBeNull();
  } finally { app.dispose(); }
});

it('keeps an uncertain personal save bound to the original Check without a second write', async () => {
  const { reader, personalAssessment: service } = personalFixture();
  service.facts.mockRejectedValueOnce('store_unavailable');
  service.assess.mockRejectedValue('write_outcome_unknown');
  const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
  try {
    await openShelf('direct'); click('Review opening'); await ready(); click('Review for this goal');
    enterLocalCriterion(host); click('Use Career profile'); await ready();
    expect(host.textContent).toContain('could not be read'); expect(service.review).not.toHaveBeenCalled();
    click('Continue without facts'); click('Review assessment'); await ready();
    expect(service.review.mock.calls[0][1].selectedFacts).toEqual([]);
    click('Assess for Electrical engineering'); await ready();
    const original = service.assess.mock.calls[0][0];
    click('Check this assessment'); await ready();
    expect(service.check).toHaveBeenCalledExactlyOnceWith(original);
    expect(service.assess).toHaveBeenCalledTimes(1); expect(find(host, 'Assess for Electrical engineering')).toBeUndefined();
  } finally { app.dispose(); }
});

it.each(['initial denial', 'failed refresh'] as const)('keeps explicit fact-free recovery after editing the form following %s', async mode => {
  const { reader, personalAssessment: service } = personalFixture();
  const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
  try {
    await openShelf('direct'); click('Review opening'); await ready(); click('Review for this goal');
    enterLocalCriterion(host);
    if (mode === 'failed refresh') {
      click('Use Career profile'); await ready();
      [...host.querySelectorAll('label')].find(row => row.textContent?.includes(fact.contribution))!.querySelector('input')!.click();
    }
    service.facts.mockRejectedValueOnce('review_unavailable');
    click(mode === 'failed refresh' ? 'Refresh Career profile' : 'Use Career profile'); await ready();
    expect(find(host, 'Continue without facts')).toBeDefined();
    click('Add criterion'); click('Remove criterion 2');
    expect(find(host, 'Continue without facts')).toBeDefined();
    click('Continue without facts'); click('Review assessment'); await ready();
    expect(service.review.mock.calls[0][1].selectedFacts).toEqual([]);
  } finally { app.dispose(); }
});

it('preserves the original uncertain Check through a deliberate new review and a same-child return', async () => {
  const { reader, personalAssessment: service } = personalFixture();
  service.assess.mockRejectedValue('write_outcome_unknown');
  const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
  try {
    await openShelf('direct'); click('Review opening'); await ready(); click('Review for this goal'); enterLocalCriterion(host);
    click('Review assessment'); await ready(); click('Assess for Electrical engineering'); await ready();
    const original = service.assess.mock.calls[0][0];
    click('Check this assessment'); await ready();
    expect(host.textContent).toContain('may still have been saved');
    service.review.mockImplementationOnce(async (_reference, plan, completeness) => ({
      receipt: { review: { ...original.review, operationId: second, completeness }, reviewDigest: 'b'.repeat(64), criteria: plan, observation: source }, facts: [],
    }));
    click('Start a new review'); await ready();
    expect(service.assess).toHaveBeenCalledTimes(1); expect(service.review).toHaveBeenCalledTimes(1);
    expect(find(host, 'Check this assessment')).toBeDefined();
    enterLocalCriterion(host); click('Review assessment'); await ready(); click('Assess for Electrical engineering'); await ready();
    expect(service.assess.mock.calls[1][0].review.operationId).toBe(second);
    click('Back to search results'); await ready(); click('Review opening'); await ready();
    const checks = [...host.querySelectorAll('button')].filter(b => b.textContent?.startsWith('Check'));
    const earlier = checks.find(b => b.getAttribute('aria-label')?.includes(original.review.operationId));
    expect(earlier).toBeDefined(); earlier!.click(); await ready();
    expect(service.check).toHaveBeenLastCalledWith(original); expect(service.assess).toHaveBeenCalledTimes(2);
  } finally { app.dispose(); }
});

it('keeps a second prepared review intact while the earlier original Check is held', async () => {
  const { reader, personalAssessment: service } = personalFixture();
  service.assess.mockRejectedValue('write_outcome_unknown');
  const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
  try {
    await openShelf('direct'); click('Review opening'); await ready(); click('Review for this goal'); enterLocalCriterion(host);
    click('Review assessment'); await ready(); click('Assess for Electrical engineering'); await ready();
    const original = service.assess.mock.calls[0][0];
    click('Check this assessment'); await ready(); click('Start a new review');
    service.review.mockImplementationOnce(async (_reference, plan, completeness) => ({
      receipt: { review: { ...original.review, operationId: second, completeness }, reviewDigest: 'b'.repeat(64), criteria: plan, observation: source }, facts: [],
    }));
    enterLocalCriterion(host); click('Review assessment'); await ready();
    let release!: (value: VerifiedAssessmentReceipt | null) => void;
    service.check.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    click('Check this assessment'); await ready();
    const assess = find(host, 'Assess for Electrical engineering');
    expect(assess.getAttribute('aria-disabled')).toBe('true');
    assess.click(); await ready();
    expect(service.assess).toHaveBeenCalledTimes(1);
    release(null); await ready();
    expect(find(host, 'Assess for Electrical engineering')).toBe(assess);
    expect(assess.getAttribute('aria-disabled')).not.toBe('true');
    assess.click(); await ready();
    expect(service.assess).toHaveBeenCalledTimes(2);
    expect(service.assess.mock.calls[1][0].review.operationId).toBe(second);
  } finally { app.dispose(); }
});

it.each(['changed review choices', 'focused profile access'] as const)('retires old private material and keeps the safe return on lost entry after %s', async mode => {
  const { reader, personalAssessment: service } = personalFixture();
  const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
  try {
    await openShelf('direct'); click('Review opening'); await ready(); click('Review for this goal'); enterLocalCriterion(host);
    if (mode === 'changed review choices') {
      click('Use Career profile'); await ready();
      const choice = [...host.querySelectorAll('label')].find(row => row.textContent?.includes(fact.contribution))!.querySelector('input')!;
      choice.click();
      let reject!: (error: unknown) => void;
      service.review.mockImplementationOnce(() => new Promise((_resolve, fail) => { reject = fail; }));
      click('Review assessment'); await ready();
      const input = [...host.querySelectorAll('label')].find(row => row.textContent?.includes('Accepted values'))!.querySelector('input')!;
      input.focus(); input.value = 'Changed local title'; input.dispatchEvent(new Event('input', { bubbles: true }));
      expect(host.textContent).toContain(fact.contribution);
      reject('stale_parent'); await ready();
    } else {
      service.facts.mockRejectedValueOnce(new VerifiedOpeningEntryUnavailable());
      click('Use Career profile'); await ready();
    }
    expect(host.querySelector('.personal-opening-assessment')).toBeNull();
    expect(host.textContent).not.toContain(fact.contribution);
    expect(host.textContent).toContain('current applicant could not be confirmed');
    expect(document.activeElement?.id).toBe('verified-opening-results-heading');
    expect(find(host, 'Back to goal')).toBeDefined();
    expect(service.assess).not.toHaveBeenCalled();
  } finally { app.dispose(); }
});

it.each(['partial', 'exact'] as const)('describes only effective numerical completeness in cold personal History: %s', async mode => {
  const service = entry();
  const reviewed = await service.review(reference, []);
  const request = { review: { ...reviewed.receipt.review, completeness: [{ criterion: 'validation', selectedFacts: mode === 'exact' ? [selected] : [] }] },
    reviewDigest: reviewed.receipt.reviewDigest };
  const saved = result(request); saved.decision.personal = { facts: [{ ...fact, confirmedAt: '2026-03-05T12:00:00.000Z' }], assessedAt: source.observedAt + 1 };
  saved.decision.assessment.plan = structuredClone(criteria);
  const rule = saved.decision.assessment.plan.criteria[0].rule;
  if (rule.kind === 'employer') rule.factExhaustive = mode === 'exact';
  service.check.mockResolvedValue(saved);
  const panel = document.createElement('section'); document.body.append(panel);
  const screen = mountVerifiedOpeningHistory(panel, goal, { ...service, history: async () => [{ goalId: goal.id, request, source,
    title: source.title, posting: source.identity.postingId, observedAt: source.observedAt }] }, 'Back to goal', () => {});
  try {
    await flush(); panel.querySelector<HTMLButtonElement>('li > button')!.click(); await flush();
    expect(panel.textContent).toContain(mode === 'exact' ? 'Completeness confirmed' : 'Completeness not confirmed');
    expect(panel.textContent?.includes('Completeness confirmed for:')).toBe(mode === 'exact');
    expect(panel.textContent).toContain(fact.contribution); expect(panel.textContent).toContain(selected.revision);
  } finally { screen.dispose(); }
});

it.each(['stale_parent', 'temporary'] as const)('retires History only on a lost entry while an earlier Check is pending: %s', async mode => {
  const service = entry(); const reviewed = await service.review(reference, []);
  const request = { review: reviewed.receipt.review, reviewDigest: reviewed.receipt.reviewDigest };
  let release!: (value: VerifiedAssessmentReceipt) => void; service.check.mockImplementation(() => new Promise(resolve => { release = resolve; }));
  const historyPage = vi.fn().mockResolvedValueOnce({ rows: [{ goalId: goal.id, request, source, title: source.title,
    posting: source.identity.postingId, observedAt: source.observedAt }], next: { after: first, seal: 'a'.repeat(64) } })
    .mockRejectedValueOnce(mode === 'stale_parent' ? new VerifiedOpeningEntryUnavailable() : 'review_unavailable');
  const panel = document.createElement('section'); document.body.append(panel);
  const screen = mountVerifiedOpeningHistory(panel, goal, { ...service, historyPage }, 'Back to goal', () => {});
  try {
    await flush(); panel.querySelector<HTMLButtonElement>('li > button')!.click(); find(panel, 'More saved assessments').click(); await flush();
    release(result(request)); await flush();
    expect(!!panel.querySelector('li > button')).toBe(mode === 'temporary');
    expect(panel.textContent?.includes('At assessment')).toBe(mode === 'temporary');
    expect(find(panel, 'Back to goal')).toBeDefined();
  } finally { screen.dispose(); }
});

it('does not transfer late personal History focus after the reader deliberately scrolls', async () => {
  const service = entry(); const reviewed = await service.review(reference, []);
  const request = { review: reviewed.receipt.review, reviewDigest: reviewed.receipt.reviewDigest };
  let release!: (value: VerifiedAssessmentReceipt) => void; service.check.mockImplementation(() => new Promise(resolve => { release = resolve; }));
  const panel = document.createElement('section'); document.body.append(panel);
  const screen = mountVerifiedOpeningHistory(panel, goal, { ...service, history: async () => [{ goalId: goal.id, request, source,
    title: source.title, posting: source.identity.postingId, observedAt: source.observedAt }] }, 'Back to goal', () => {});
  try {
    await flush(); const row = panel.querySelector<HTMLButtonElement>('li > button')!; row.focus(); row.click();
    window.dispatchEvent(new WheelEvent('wheel')); release(result(request)); await flush();
    expect(panel.textContent).toContain('At assessment'); expect(document.activeElement).toBe(row);
  } finally { screen.dispose(); }
});

it('visibly requires a current name for a numeric employer criterion instead of reusing its hidden prior value', async () => {
  const { reader } = personalFixture(); const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
  try {
    await openShelf('direct'); click('Review opening'); await ready(); click('Review for this goal'); enterLocalCriterion(host);
    const type = host.querySelector<HTMLSelectElement>('#matching-type-0')!; type.value = 'employer'; type.dispatchEvent(new Event('change', { bubbles: true }));
    const format = host.querySelector<HTMLSelectElement>('#matching-format-0')!; format.value = 'number'; format.dispatchEvent(new Event('change', { bubbles: true }));
    const label = host.querySelector<HTMLInputElement>('#matching-label-0')!;
    expect(label.required).toBe(true); expect(label.closest('label')?.textContent).not.toContain('optional');
  } finally { app.dispose(); }
});

function numericCriterion(host: HTMLElement, index: number, label: string, prefix: string) {
  const type = host.querySelector<HTMLSelectElement>(`#matching-type-${index}`)!;
  type.value = 'employer'; type.dispatchEvent(new Event('change', { bubbles: true }));
  const format = host.querySelector<HTMLSelectElement>(`#matching-format-${index}`)!;
  format.value = 'number'; format.dispatchEvent(new Event('change', { bubbles: true }));
  const name = host.querySelector<HTMLInputElement>(`#matching-label-${index}`)!;
  const group = name.closest('fieldset')!;
  const fill = (caption: string, value: string) => {
    const row = [...group.querySelectorAll('label')].find(item => item.textContent?.includes(caption))!;
    const input = row.querySelector('input')!; input.value = value; input.dispatchEvent(new Event('input', { bubbles: true }));
  };
  name.value = label; name.dispatchEvent(new Event('input', { bubbles: true }));
  fill('Words before the value in the posting', prefix); fill('Words before the value in a confirmed contribution', 'Confirmed ');
  fill('Unit in the source', 'years');
}

it.each(['duplicate names', 'failed confirmation'] as const)('keeps numerical completeness attributable and recoverable: %s', async mode => {
  const { reader, personalAssessment: service } = personalFixture();
  const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
  try {
    await openShelf('direct'); click('Review opening'); await ready(); click('Review for this goal');
    numericCriterion(host, 0, 'Experience', 'Validation: ');
    if (mode === 'duplicate names') { click('Add criterion'); numericCriterion(host, 1, 'Experience', 'Firmware: '); }
    click('Use Career profile'); await ready();
    [...host.querySelectorAll('label')].find(row => row.textContent?.includes(fact.contribution))!.querySelector('input')!.click();
    click('Review assessment'); await ready();
    const controls = [...host.querySelectorAll('button')].filter(b => b.textContent?.startsWith('Confirm these facts cover all my relevant experience for'));
    expect(controls).toHaveLength(mode === 'duplicate names' ? 2 : 1);
    if (mode === 'duplicate names') expect(controls[0].textContent).not.toBe(controls[1].textContent);
    else {
      service.review.mockRejectedValueOnce('invalid_request');
      controls[0].focus(); controls[0].click(); await ready();
      expect(document.activeElement).toBe(find(host, 'Review assessment'));
      expect(find(host, 'Assess for Electrical engineering')).toBeUndefined();
    }
  } finally { app.dispose(); }
});

it('uses separate typed personal native actions on the current child, keeping public search separate', async () => {
  const { personalAssessment: service } = personalFixture();
  const native = vi.fn(async (_command: string, args?: Record<string, unknown>) => {
    const input = args?.input as { action: string; entry: string; request: { action: string } };
    expect(_command).toBe('goal_campaign_search'); expect(input.entry).toBe(second);
    if (input.request.action === 'search') return { openings: [], next: null, unavailableSources: [] };
    if (input.request.action === 'facts') return await service.facts(reference);
    if (input.request.action === 'history') return { rows: [], next: null };
    return null;
  });
  const child = { feature: 'verified_openings' as const, useCurrent: <T>(work: (id: string) => Promise<T>) => work(second),
    returnToParent: () => undefined, close() {} };
  // The added opt-in is passed only by the two ordinary person routes.
  const reader = Reflect.apply(nativeVerifiedOpenings, null, [child, native, false, true]) as VerifiedOpeningReader &
    { personalAssessment: typeof service };
  await reader.search({ terms: '', continuation: null });
  expect(reader.personalAssessment).toBeDefined();
  expect(await reader.personalAssessment.facts(reference)).toEqual(await service.facts(reference));
  expect(await reader.history?.historyPage?.(null)).toEqual({ rows: [], next: null });
  expect(native.mock.calls.map(([, arg]) => arg?.input)).toEqual([
    { action: 'current_verified_opening', entry: second, request: { action: 'search', terms: '', continuation: null } },
    { action: 'personal_opening_assessment', entry: second, request: { action: 'facts', reference } },
    { action: 'personal_opening_assessment', entry: second, request: { action: 'history', continuation: null } },
  ]);
});

it.each([
  ['direct', 'saved'], ['agent', 'saved'], ['direct', 'unconfirmed'], ['agent', 'unconfirmed'],
  ['direct', 'read-only return'], ['agent', 'read-only return'],
] as const)('returns from %s to the same original assessment when History is %s', async (surface, outcome) => {
  const service = entry();
  let original: OriginalAssessment | null = null;
  let searches = 0, previews = 0;
  const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
  service.assess.mockImplementation(async request => { original = { request, source }; throw 'write_outcome_unknown'; });
  service.check.mockImplementation(async request => outcome === 'saved' ? result(request) : null);
  const history = vi.fn(async () => original && outcome === 'saved' ? [{ ...original, goalId: goal.id, title: opening.title,
    posting: opening.identity.postingId, observedAt: opening.observedAt }] : []);
  const reader = { search: async () => { searches++; return { openings: [opening], next: null, unavailableSources: [] }; },
    preview: async () => { previews++; return { status: 'available' as const, opening, observation: {
      ...opening, text: 'Validation experience required.' } }; }, assessment: { ...service, history } };
  let entered = false;
  const readerForEntry = vi.fn((_goal: { id: string }, _surface: 'agent' | 'direct') => {
    if (outcome === 'read-only return' && entered) {
      return { search: reader.search, preview: reader.preview, history: { history, check: service.check } };
    }
    entered = true;
    return { ...reader, assessment: { ...reader.assessment } };
  });
  const { host, app, click, ready, openShelf } = mountedGoal(readerForEntry);
  try {
    await openShelf(surface); click('Review opening'); await ready();
    click('Assess for Electrical engineering'); await ready();
    click('Check this assessment'); await ready();
    expect(host.textContent).toContain(outcome === 'saved' ? 'Original verified posting' : 'The original assessment is unconfirmed');
    expect(service.assess).toHaveBeenCalledTimes(1);
    click(surface === 'agent' ? 'Back to agent session' : 'Back to goal'); await ready();
    if (surface === 'agent') { click('Back to goal'); await ready(); }
    click('Requirements and evidence for previously verified openings'); await ready();
    const historical = Array.from(host.querySelectorAll('button')).find(b => b.textContent?.startsWith('Read assessment ·'));
    if (outcome === 'saved') {
      expect(historical).toBeDefined();
      historical!.focus(); historical!.click(); await ready();
      expect(host.textContent).toContain('Original verified posting');
      expect(document.activeElement?.textContent).toBe('Requirements and evidence for Electrical engineering');
      click('Back to goal'); await ready();
      expect(document.activeElement?.textContent).toBe('Requirements and evidence for previously verified openings');
    } else {
      expect(historical).toBeUndefined();
      expect(host.textContent).toContain('No saved assessments');
      click('Back to goal'); await ready();
      if (surface === 'direct') {
        click('Open agent session'); await ready(); click('Choose a source');
      }
      click('Previously verified openings'); await ready(); click('Review opening'); await ready();
      expect(find(host, 'Assess for Electrical engineering')).toBeUndefined();
      click('Check this assessment'); await ready();
      expect(host.textContent).toContain('The original assessment is unconfirmed');
      expect(host.textContent).not.toContain('Original assessment recovered');
    }
    expect(service.review).toHaveBeenCalledTimes(1);
    expect(service.assess).toHaveBeenCalledTimes(1);
    expect(service.check.mock.calls.map(([r]) => r)).toEqual([original!.request, original!.request]);
    expect(history).toHaveBeenCalledTimes(1);
    const surfaces = outcome === 'saved' ? [surface, 'direct'] : [surface, 'direct', surface === 'direct' ? 'agent' : 'direct'];
    expect(readerForEntry.mock.calls.map(([, surface]) => surface)).toEqual(surfaces);
    const entries = outcome === 'saved' ? 1 : 2;
    expect(searches).toBe(entries); expect(previews).toBe(entries);
  } finally { app.dispose(); }
});

it.each(['committed', 'unconfirmed', 'changed source'] as const)('pages cold History through its actual child and checks only the last original when %s', async outcome => {
  async function ready() { for (let i = 0; i < 20; i++) await Promise.resolve(); }
  const operation = (index: number) => '27b3c78c-c5ad-463b-a884-' + String(index + 1).padStart(12, '0');
  const originals = Array.from({ length: 21 }, (_, index) => ({
    goalId: goal.id, title: source.title, posting: source.identity.postingId, observedAt: source.observedAt, source,
    request: { review: { version: 1, operationId: operation(index), contextId: second, contextRevision: 1, reference, completeness: [] },
      reviewDigest: 'a'.repeat(64) },
  }));
  const cursor = { after: operation(19), seal: '9'.repeat(64) };
  const expected = originals[20];
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'enter_verified_openings') return second;
    if (command !== 'goal_campaign_search') throw new Error('Unexpected History command ' + command);
    const input = args?.input as { action: string; entry: string; request: { action: string; continuation?: unknown; original?: unknown } };
    expect([input.action, input.entry, Object.keys(input).sort()]).toEqual(['current_verified_opening', second, ['action', 'entry', 'request']]);
    if (input.request.action === 'history') {
      if (input.request.continuation === null) return { rows: originals.slice(0,20), next: cursor };
      expect(input.request.continuation).toEqual(cursor);
      return { rows: [expected], next: null };
    }
    expect(input.request).toEqual({ action: 'check', original: expected.request });
    if (outcome === 'unconfirmed') return null;
    const saved = result(expected.request);
    if (outcome === 'changed source') saved.decision.observation.sourceUrl += '/different';
    return saved;
  });
  const parent = new RetainedSearchEntry(native, goal.id, Promise.resolve(first));
  const child = parent.openFeature('verified_openings');
  const panel = document.createElement('section');
  document.body.append(panel);
  const mounted = mountVerifiedOpeningHistory(panel, goal, nativeVerifiedOpenings(child, native, true)?.history, 'Back to goal', () => {});
  await ready();
  expect(native).toHaveBeenCalledTimes(2);
  expect(panel.querySelectorAll('li > button')).toHaveLength(20);
  const more = find(panel, 'More saved assessments'); more.focus(); more.click(); await ready();
  expect(panel.querySelectorAll('li > button')).toHaveLength(21);
  const last = panel.querySelectorAll<HTMLButtonElement>('li > button')[20];
  expect(last.textContent).toContain(operation(20));
  last.focus(); last.click(); await ready();
  expect(native).toHaveBeenCalledTimes(4);
  expect(panel.textContent).toContain(outcome === 'committed' ? 'Original assessment recovered.' : 'The original assessment could not be confirmed.');
  expect(panel.textContent?.includes('At assessment')).toBe(outcome === 'committed');
  mounted.dispose(); child?.close();
});

it('withholds a foreign History page before painting its row or invoking exact Check', async () => {
  const service = entry();
  const review = await service.review(reference, []);
  const request = { review: review.receipt.review, reviewDigest: review.receipt.reviewDigest };
  const panel = document.createElement('section'); document.body.append(panel);
  const view = mountVerifiedOpeningHistory(panel, goal, { ...service, history: async () => [{ goalId: second,
    request, source, title: 'Another goal’s record', posting: '4201', observedAt: 1760700000 }] }, 'Back to goal', () => {});
  await flush();
  expect(panel.textContent).not.toContain('Another goal’s record');
  expect(service.check).not.toHaveBeenCalled();
  expect(panel.textContent).toContain('could not be read for this goal');
  view.dispose();
});

it.each([
  ['review', 'original URL', { sourceUrl: 'https://other.example.test/4201' }],
  ['review', 'original time', { observedAt: source.observedAt + 1 }],
  ['assess', 'original URL', { sourceUrl: 'https://other.example.test/4201' }],
  ['assess', 'original time', { observedAt: source.observedAt + 1 }],
  ['check', 'original URL', { sourceUrl: 'https://other.example.test/4201' }],
  ['check', 'original time', { observedAt: source.observedAt + 1 }],
  ['check', 'original quote', { text: 'An unrelated quotation.' }],
] as const)('withholds the %s response when its %s differs from the original selection', async (stage, _, changes) => {
  const service = entry();
  if (stage === 'review') {
    const current = await service.review(reference, []);
    service.review.mockResolvedValue({ ...current, receipt: { ...current.receipt, observation: { ...source, ...changes } } });
  }
  const changed = (request: OriginalAssessment['request']) => {
    const returned = result(request);
    Object.assign(returned.decision.observation, changes);
    return returned;
  };
  if (stage === 'assess') service.assess.mockImplementation(async request => changed(request));
  else service.assess.mockRejectedValue('write_outcome_unknown');
  service.check.mockImplementation(async request => changed(request));
  const { panel } = mount(service);
  await flush();
  if (stage === 'review') {
    expect(find(panel, 'Assess for Electrical engineering')).toBeUndefined();
    expect(panel.textContent).toContain('could not be verified');
    expect(service.assess).not.toHaveBeenCalled();
  } else {
    find(panel, 'Assess for Electrical engineering').click(); await flush();
    if (stage === 'check') { find(panel, 'Check this assessment').click(); await flush(); }
    expect(panel.textContent).toContain('original assessment is unconfirmed');
    expect(panel.textContent).not.toContain('Original verified posting');
    expect(service.assess).toHaveBeenCalledTimes(1);
  }
  expect(panel.textContent).not.toContain('https://other.example.test');
  expect(panel.textContent).not.toContain('An unrelated quotation.');
});

it('reports an older unattributable source while keeping the other exact saved assessment available', async () => {
  const service = entry();
  const receipt = (await service.review(reference, [])).receipt;
  const request = { review: receipt.review, reviewDigest: receipt.reviewDigest };
  const exact = { goalId: goal.id, request, source, title: source.title, posting: source.identity.postingId, observedAt: source.observedAt };
  const incomplete = { ...exact, source: { ...source, sourceUrl: '' } };
  const panel = document.createElement('section'); document.body.append(panel);
  const screen = mountVerifiedOpeningHistory(panel, goal, { ...service, history: async () => [incomplete, exact] },
    'Back to goal', () => {});
  await flush();
  expect(Array.from(panel.querySelectorAll('button')).filter(b => b.textContent?.startsWith('Read assessment'))).toHaveLength(1);
  expect(panel.textContent).toContain('original source for some saved assessments could not be confirmed');
  expect(service.check).not.toHaveBeenCalled();
  screen.dispose();
});

for (const surface of ['direct', 'agent'] as const) {
  it.each([
    ['rejected next page', 'local'], ['final page', 'local'], ['completeness review', 'local'], ['assessment', 'local'],
    ['rejected next page', 'outside'], ['final page', 'outside'], ['completeness review', 'outside'], ['assessment', 'outside'],
    ['rejected next page', 'blurred'], ['final page', 'blurred'], ['completeness review', 'blurred'], ['assessment', 'blurred'],
    ['rejected next page', 'reactivated elsewhere'], ['final page', 'reactivated elsewhere'],
    ['completeness review', 'reactivated elsewhere'], ['assessment', 'reactivated elsewhere'],
  ] as const)('settles a delayed %s with %s keyboard focus through the ' + surface + ' route', async (stage, focus) => {
    const service = entry();
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    const firstPage = { openings: [opening], next: { offset: 20, seal: 'a'.repeat(64) }, unavailableSources: [] };
    const reader: VerifiedOpeningReader = { assessment: service,
      search: async ({continuation}) => {
        if (!continuation) return firstPage;
        await pending;
        if (stage === 'rejected next page') throw 'stale_revision';
        return { ...firstPage, next: null };
      },
      preview: async () => ({ status: 'available', opening, observation: source }),
    };
    const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
    const blurred = focus === 'blurred' || focus === 'reactivated elsewhere';
    const windowFocus = vi.spyOn(document, 'hasFocus');
    function blur() {
      if (!blurred) return;
      windowFocus.mockReturnValue(false);
      window.dispatchEvent(new Event('blur'));
    }
    async function reactivate(destination: HTMLElement | null | undefined, outside: HTMLElement) {
      if (!blurred) return;
      expect(document.activeElement).not.toBe(destination);
      windowFocus.mockReturnValue(true);
      window.dispatchEvent(new Event('focus'));
      if (focus === 'reactivated elsewhere') outside.focus();
      await ready();
    }
    try {
      await openShelf(surface);
      const outside = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
      if (stage === 'rejected next page' || stage === 'final page') {
        const next = find(host, 'Next page of verified openings');
        click('Next page of verified openings');
        if (focus === 'outside') outside.focus();
        blur(); release(); await ready();
        expect(next.hidden).toBe(true);
        const target = host.querySelector('h2');
        await reactivate(target, outside);
        expect(document.activeElement).toBe(focus === 'outside' || focus === 'reactivated elsewhere' ? outside : target);
        return;
      }
      click('Review opening'); await ready();
      const confirmation = find(host, 'Confirm these facts cover all my relevant experience for Validation experience');
      const assess = find(host, 'Assess for Electrical engineering');
      if (stage === 'completeness review') {
        const review = service.review.getMockImplementation()!;
        service.review.mockImplementationOnce(async (...args) => { await pending; return review(...args); });
        confirmation.focus(); confirmation.click();
        (focus === 'outside' ? outside : assess).focus();
      } else {
        service.assess.mockImplementationOnce(async request => { await pending; return result(request); });
        assess.focus(); assess.click();
        (focus === 'outside' ? outside : confirmation).focus();
      }
      blur(); release(); await ready();
      const target = stage === 'completeness review' ? find(host, 'Assess for Electrical engineering')
        : Array.from(host.querySelectorAll('h3')).find(h => h.textContent === 'Requirements and evidence for Electrical engineering');
      expect(target).toBeDefined();
      await reactivate(target, outside);
      expect(document.activeElement).toBe(focus === 'outside' || focus === 'reactivated elsewhere' ? outside : target);
      expect(service.assess).toHaveBeenCalledTimes(stage === 'assessment' ? 1 : 0);
    } finally { windowFocus.mockRestore(); app.dispose(); }
  });
}

for (const surface of ['direct', 'agent'] as const) {
  it.each([
    ['reviewed', 'disclosure'], ['held', 'disclosure'], ['saved', 'disclosure'], ['criterion removed', 'disclosure'],
    ['reviewed', 'outside'], ['held', 'outside'], ['saved', 'outside'],
  ] as const)('settles %s evidence while retaining %s focus through ' + surface, async (settlement, focus) => {
    const service = entry();
    const opening = { ...source, reference, employer: null, originGoalLabel: null };
    const reader: VerifiedOpeningReader = { assessment: service,
      search: async () => ({ openings: [opening], next: null, unavailableSources: [] }),
      preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, click, openShelf, ready } = mountedGoal(() => reader);
    try {
      await openShelf(surface); click('Review opening'); await ready();
      let release!: () => void;
      const wait = new Promise<void>(done => { release = done; });
      const saved = settlement === 'saved';
      const originalReview = service.review.getMockImplementation()!;
      service.review.mockImplementationOnce(async (...args) => {
        await wait;
        if (settlement === 'held') throw new Error('Review held');
        const reviewed = await originalReview(...args);
        if (settlement === 'criterion removed') {
          reviewed.receipt.criteria = { ...criteria, criteria: criteria.criteria.map(c => ({ ...c, key: 'other' })) };
        }
        return reviewed;
      });
      service.assess.mockImplementationOnce(async request => { await wait; return result(request); });
      click(saved ? 'Assess for ' + goal.title : 'Confirm these facts cover all my relevant experience for Validation experience');
      const summary = Array.from(host.querySelectorAll('summary')).find(el => el.textContent === 'Comparison details')!;
      summary.parentElement!.setAttribute('open', '');
      summary.focus();
      expect(document.activeElement).toBe(summary);
      const outside = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
      if (focus === 'outside') outside.focus();
      release(); await ready();
      expect(service.review).toHaveBeenCalledTimes(saved ? 1 : 2);
      expect(service.assess).toHaveBeenCalledTimes(saved ? 1 : 0);
      if (settlement === 'reviewed') {
        const updated = Array.from(host.querySelectorAll('summary')).find(el => el.textContent === 'Comparison details')!;
        expect((updated.parentElement as HTMLDetailsElement).open).toBe(true);
        expect(document.activeElement).toBe(focus === 'outside' ? outside : updated);
      } else {
        const heading = Array.from(host.querySelectorAll('h3')).find(el => el.textContent === (saved
          ? 'Requirements and evidence for ' + goal.title : 'Matching criteria'));
        expect(document.activeElement).toBe(focus === 'outside' ? outside : heading);
      }
    } finally { app.dispose(); }
  });
}


for (const surface of ['direct', 'agent'] as const) {
  it.each(['final page', 'busy', 'stale', 'withdrawal', 'unchanged'] as const)(
    'settles a delayed %s after keyboard movement through the ' + surface + ' opening reader', async outcome => {
      const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
      const cursor = { offset: 20, seal: 'a'.repeat(64) };
      const firstPage = { openings: [opening], next: cursor, unavailableSources: [] };
      const finalPage = { ...firstPage, openings: [], next: null };
      let release!: () => void;
      const pending = new Promise<void>(resolve => { release = resolve; });
      const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(firstPage)
        .mockImplementationOnce(async () => {
          await pending;
          if (outcome === 'withdrawal') throw new VerifiedOpeningEntryUnavailable();
          if (outcome === 'stale') throw 'stale_revision';
          if (outcome === 'busy') throw 'review_unavailable';
          return finalPage;
        }).mockResolvedValue(finalPage);
      const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
      const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
      try {
        await openShelf(surface);
        const next = find(host, 'Next page of verified openings');
        const outside = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
        const row = find(host, 'Review opening');
        click('Next page of verified openings');
        if (outcome !== 'unchanged') {
          next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true })); outside.focus();
          outside.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true })); next.focus();
        }
        release(); await ready();
        if (outcome === 'withdrawal') {
          expect(row.isConnected).toBe(false);
          expect(next.hidden).toBe(true);
          expect(host.textContent).toContain('Career profile');
          return;
        }
        if (outcome === 'unchanged') {
          expect(next.hidden).toBe(true);
          expect(document.activeElement?.getAttribute('aria-describedby')).toBe('verified-opening-results-status');
          return;
        }
        expect(document.activeElement).toBe(next);
        expect(next.hidden).toBe(false);
        expect(row.isConnected).toBe(true);
        expect(host.querySelector('.verified-opening-status')?.getAttribute('aria-live')).toBe('polite');
        expect(next.textContent).toBe(outcome === 'stale' ? 'Restart search from first page' : 'Next page of verified openings');
        next.click(); await ready();
        expect(search.mock.calls.at(-1)?.[0].continuation).toEqual(outcome === 'stale' ? null : cursor);
        expect(next.hidden).toBe(true);
      } finally { app.dispose(); }
    });

  it.each([false, true])('respects direction movement (%s) during preview Back through the ' + surface + ' opening reader', async moved => {
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    const firstPage = { openings: [opening], next: null, unavailableSources: [] };
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(firstPage)
      .mockImplementationOnce(async () => { await pending; return firstPage; });
    const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
    try {
      await openShelf(surface); click('Review opening'); await ready(); click('Back to search results');
      const heading = host.querySelector('#verified-opening-results-heading')!;
      if (moved) heading.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
      release(); await ready();
      expect(document.activeElement).toBe(moved ? heading : find(host, 'Review opening'));
    } finally { app.dispose(); }
  });
}


for (const surface of ['direct', 'agent'] as const) {
  it.each(['held entry', 'Tab before entry reply'] as const)(
    'gives one owned first arrival for %s through the ' + surface + ' public-opening parent', async activity => {
      const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
      const firstPage = { openings: [opening], next: null, unavailableSources: [] };
      let release!: () => void;
      const pending = new Promise<void>(resolve => { release = resolve; });
      const search = vi.fn<VerifiedOpeningReader['search']>().mockImplementationOnce(async () => { await pending; return firstPage; })
        .mockResolvedValueOnce({ ...firstPage, openings: [] });
      const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
      const { host, app, ready, openShelf } = mountedGoal(() => reader);
      try {
        await openShelf(surface, activity === 'held entry');
        const heading = host.querySelector('#verified-openings-heading')!;
        const input = host.querySelector<HTMLInputElement>('#verified-opening-terms')!;
        const status = host.querySelector('.verified-opening-status')!;
        expect(document.activeElement).not.toBe(heading);
        if (activity === 'held entry') {
          const answer = 'Showing 1 opening, number 1.';
          const title = 'Previously verified openings';
          const arrived = vi.fn(() => ({
            title: heading.textContent,
            description: heading.getAttribute('aria-describedby'),
            answer: heading.querySelector('[role="status"]'),
          }));
          heading.addEventListener('focus', arrived);
          expect(status.textContent).toBe('Reading verified openings…');
          release(); await ready();
          expect(document.activeElement).not.toBe(heading);
          expect(arrived).not.toHaveBeenCalled();
          expect(status.isConnected).toBe(false);
          expect(heading.textContent).toBe(title);
          const settled = host.querySelector('.verified-opening-status')!;
          expect(host.querySelectorAll('.verified-opening-status')).toHaveLength(1);
          expect(settled.parentElement).toBe(heading.parentElement);
          expect(settled.textContent).toBe(answer);
          expect(settled.getAttribute('role')).toBe('status');
          expect(settled.getAttribute('aria-live')).toBe('off');
          document.body.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
          await ready();
          expect(document.activeElement).toBe(heading);
          expect(arrived).toHaveBeenCalledTimes(1);
          const arrival = arrived.mock.results[0].value;
          expect(arrival.title).toBe(title + ' ' + answer);
          expect(arrival.description).toBeNull();
          expect(arrival.answer).toBe(settled);
          expect(heading.getAttribute('aria-describedby')).toBeNull();
          const name = heading.querySelector('#verified-openings-name')!;
          expect(name.textContent).toBe(title);
          expect(heading.closest('.verified-openings')?.getAttribute('aria-labelledby')).toBe(name.id);
          expect(heading.querySelector('[role="status"]')).toBe(settled);
          expect(host.querySelectorAll('.verified-opening-status')).toHaveLength(1);
          expect(settled.getAttribute('aria-live')).toBe('off');
          expect(search).toHaveBeenCalledTimes(1);
        } else {
          document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }));
          expect(document.activeElement).toBe(input);
          input.value = 'new'; input.dispatchEvent(new Event('input'));
          input.form!.requestSubmit(); await ready();
          release(); await ready();
          expect(heading.hasAttribute('aria-describedby')).toBe(false);
          expect(host.querySelector('.verified-opening-status')?.textContent).toBe('No verified openings match this search.');
          expect(status.isConnected).toBe(false);
          expect(search).toHaveBeenCalledTimes(2);
        }
      } finally { app.dispose(); }
    });
}


for (const surface of ['direct', 'agent'] as const) {
  it('prevents one held Enter from activating a different control through the ' + surface + ' opening reader', async () => {
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    const firstPage = { openings: [opening], next: null, unavailableSources: [] };
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValue(firstPage);
    const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, ready, openShelf } = mountedGoal(() => reader);
    try {
      await openShelf(surface);
      const input = host.querySelector<HTMLInputElement>('#verified-opening-terms')!;
      const submit = find(host, 'Search verified openings');
      input.focus(); input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
      input.form!.requestSubmit(); await ready();
      input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true })); submit.focus();
      const repeat = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true });
      if (submit.dispatchEvent(repeat)) submit.click();
      await ready();
      expect(repeat.defaultPrevented).toBe(true);
      expect(search).toHaveBeenCalledTimes(2);
      submit.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await ready();
      expect(document.activeElement).toBe(submit);
      expect(search).toHaveBeenCalledTimes(2);
    } finally { app.dispose(); }
  });

  it.each(['final page', 'busy', 'stale', 'withdrawal', 'unchanged'] as const)(
    'settles a fast %s after held Next and later keyboard reading via the ' + surface + ' parent', async outcome => {
      const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
      const cursor = { offset: 20, seal: 'a'.repeat(64) };
      const firstPage = { openings: [opening], next: cursor, unavailableSources: [] };
      const finalPage = { ...firstPage, openings: [], next: null };
      const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(firstPage)
        .mockImplementationOnce(async () => {
          if (outcome === 'withdrawal') throw new VerifiedOpeningEntryUnavailable();
          if (outcome === 'stale') throw 'stale_revision';
          if (outcome === 'busy') throw 'review_unavailable';
          return finalPage;
        }).mockResolvedValue(finalPage);
      const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
      const { host, app, ready, openShelf } = mountedGoal(() => reader);
      try {
        await openShelf(surface);
        const next = find(host, 'Next page of verified openings');
        const outside = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
        const row = find(host, 'Review opening');
        next.focus(); next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); next.click();
        await ready();
        if (outcome === 'withdrawal') {
          expect(row.isConnected).toBe(false);
          expect(next.hidden).toBe(true);
          expect(host.textContent).toContain('Career profile');
          const neutral = document.activeElement!;
          expect(neutral.getAttribute('aria-describedby')).toBe('verified-opening-results-status');
          neutral.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await ready();
          expect(document.activeElement).toBe(neutral);
          return;
        }
        if (outcome !== 'unchanged') {
          next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true })); outside.focus();
          const repeat = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true });
          expect(outside.dispatchEvent(repeat)).toBe(false);
          expect(repeat.defaultPrevented).toBe(true);
          outside.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true })); next.focus();
        }
        next.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await ready();
        if (outcome === 'unchanged') {
          expect(next.hidden).toBe(true);
          expect(document.activeElement?.getAttribute('aria-describedby')).toBe('verified-opening-results-status');
          return;
        }
        expect(document.activeElement).toBe(next);
        expect(next.hidden).toBe(false);
        expect(row.isConnected).toBe(true);
        expect(next.textContent).toBe(outcome === 'stale' ? 'Restart search from first page' : 'Next page of verified openings');
        expect(host.querySelector('#verified-opening-results-heading')?.hasAttribute('aria-describedby')).toBe(false);
        next.click(); await ready();
        expect(search.mock.calls.at(-1)?.[0].continuation).toEqual(outcome === 'stale' ? null : cursor);
      } finally { app.dispose(); }
    });
}


for (const surface of ['direct', 'agent'] as const) {
  it.each(['Space first', 'Enter first'] as const)('finishes the original held Next on %s release via the ' + surface + ' parent', async order => {
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    const cursor = { offset: 20, seal: 'a'.repeat(64) };
    const firstPage = { openings: [opening], next: cursor, unavailableSources: [] };
    const finalPage = { ...firstPage, openings: [], next: null };
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(finalPage);
    const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, ready, openShelf } = mountedGoal(() => reader);
    try {
      await openShelf(surface);
      const next = find(host, 'Next page of verified openings');
      next.focus(); next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true })); next.click();
      await ready();
      expect(host.querySelector('.verified-opening-status')?.textContent).toContain('The next page is ready');
      const space = new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true });
      next.dispatchEvent(space);
      const keyUp = (key: 'Enter' | 'Space') => next.dispatchEvent(new KeyboardEvent('keyup', { key: key === 'Space' ? ' ' : key, code: key, bubbles: true, cancelable: true }));
      if (order === 'Space first') { if (keyUp('Space')) next.click(); keyUp('Enter'); }
      else { keyUp('Enter'); await ready(); if (keyUp('Space')) next.click(); }
      await ready();
      expect(next.getAttribute('aria-disabled')).toBe('false');
      expect(space.defaultPrevented).toBe(true);
      expect(search).toHaveBeenCalledTimes(2);
      expect(host.querySelector('.verified-opening-status')?.textContent).not.toContain('Release');
      expect(next.hidden).toBe(true);
      expect(document.activeElement?.getAttribute('aria-describedby')).toBe('verified-opening-results-status');
    } finally { app.dispose(); }
  });

  it('prevents a lost-blur repeat from activating Back via the ' + surface + ' parent', async () => {
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    const cursor = { offset: 20, seal: 'a'.repeat(64) };
    const firstPage = { openings: [opening], next: cursor, unavailableSources: [] };
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValue(firstPage);
    const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, ready, openShelf } = mountedGoal(() => reader);
    try {
      await openShelf(surface);
      const next = find(host, 'Next page of verified openings');
      const back = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
      next.focus(); next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); next.click();
      await ready(); window.dispatchEvent(new Event('blur')); await ready(); back.focus();
      const repeat = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true });
      if (back.dispatchEvent(repeat)) back.click();
      await ready();
      expect(repeat.defaultPrevented).toBe(true);
      expect(back.isConnected).toBe(true);
      expect(document.activeElement).toBe(back);
    } finally { app.dispose(); }
  });
}


for (const surface of ['direct', 'agent'] as const) {
  it('refines a complete empty query from the forward action without another read via the ' + surface + ' parent', async () => {
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    const found = { openings: [opening], next: null, unavailableSources: [] };
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(found)
      .mockResolvedValueOnce({ ...found, openings: [] }).mockResolvedValueOnce(found);
    const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, ready, openShelf } = mountedGoal(() => reader);
    try {
      await openShelf(surface);
      const input = host.querySelector<HTMLInputElement>('#verified-opening-terms')!;
      const previous = host.querySelector('.verified-opening-status')!;
      input.focus(); input.value = 'No match'; input.dispatchEvent(new Event('input'));
      input.form!.requestSubmit(); await ready();
      const heading = host.querySelector('#verified-opening-results-heading')!;
      const answer = host.querySelector('.verified-opening-status')!;
      const edit = find(host, 'Edit search');
      expect(document.activeElement).toBe(heading);
      expect(heading.getAttribute('aria-describedby')).toBe(answer.id);
      expect(previous.isConnected).toBe(false);
      expect(answer.nextElementSibling).toBe(edit);
      edit.focus(); edit.click();
      expect(document.activeElement).toBe(input);
      expect(input.value).toBe('No match');
      expect(search).toHaveBeenCalledTimes(2);
      input.value = 'Firmware'; input.dispatchEvent(new Event('input')); input.form!.requestSubmit(); await ready();
      expect(edit.isConnected).toBe(false);
      expect(host.querySelector('li')).not.toBeNull();
      expect(search).toHaveBeenCalledTimes(3);
      const exit = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
      exit.focus(); edit.click();
      expect(document.activeElement).toBe(exit);
    } finally { app.dispose(); }
  });
}

// JSDOM cannot perform native Tab travel. This checks the actual mounted DOM
// order of ordinary sequential stops, including the first summary of a closed
// disclosure; the installed comparison will exercise physical Tab.
function nextAssessmentStop(host: HTMLElement, heading: HTMLElement) {
  return [...host.querySelectorAll<HTMLElement>('button, a[href], input, select, textarea, summary, [tabindex]')].find(item => {
    if (!(heading.compareDocumentPosition(item) & Node.DOCUMENT_POSITION_FOLLOWING) || item.closest('[hidden], [inert]')
      || item.hasAttribute('disabled') || item.getAttribute('tabindex') === '-1') return false;
    const closed = item.closest('details:not([open])');
    return !closed || item === closed.querySelector(':scope > summary');
  });
}

function personalResultWithUnresolved(request: OriginalAssessment['request'], plan: MatchingPlan): VerifiedAssessmentReceipt {
  const saved = result(request);
  saved.decision.assessment.plan = plan;
  saved.decision.personal = { assessedAt: source.observedAt + 1, facts: [fact] };
  saved.decision.assessment.unresolvedCitations = [{
    kind: 'source_text', quote: source.text, verificationId: source.verificationId, textSha256: source.textSha256,
  }];
  return saved;
}

function confirmedReturn(host: HTMLElement, back: HTMLButtonElement, label: string, goalTitle = goal.title) {
  const heading = document.activeElement as HTMLElement;
  expect(heading.textContent).toBe(`Requirements and evidence for ${goalTitle}`);
  expect(heading.tagName).toBe('H3');
  expect([...host.querySelectorAll('button')].filter(button => button.textContent === label)).toEqual([back]);
  const result = heading.parentElement!;
  const outcome = [...result.querySelectorAll('p')].find(p => p.textContent === 'At assessment · Needs review')!;
  expect(outcome).toBeDefined();
  expect(outcome.compareDocumentPosition(back) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(nextAssessmentStop(host, heading)).toBe(back);
  expect(result.contains(back)).toBe(true);
  return result;
}

function readSavedEvidence(result: HTMLElement) {
  expect(result.textContent).toContain('Validation experience');
  expect(result.textContent).toContain('Required · Unknown');
  expect(result.textContent).toContain('Unresolved posting requirements');
  expect(result.textContent).toContain(fact.contribution);
  const disclosures = [...result.querySelectorAll('details')];
  const comparison = disclosures.find(detail => detail.textContent?.includes('This goal keeps unknown required evidence for review.')
    && detail.textContent?.includes('This decision compares the original official posting.'));
  expect(comparison).toBeDefined();
  expect(comparison!.open).toBe(false);
  expect(comparison!.querySelector('summary')?.textContent).toMatch(/comparison|criteria|assessment/i);
  const findings = [...result.querySelectorAll('h4')].find(h => h.textContent === 'Validation experience')!;
  expect(findings.closest('details')).toBeNull();
  const unresolved = [...result.querySelectorAll('h4')].find(h => h.textContent === 'Unresolved posting requirements')!;
  expect(unresolved.closest('details')).toBeNull();
  comparison!.open = true;
  expect(comparison!.textContent).toContain(selected.revision);
  expect(comparison!.textContent).toContain(source.title);
  const original = disclosures.find(detail => detail.querySelector('summary')?.textContent === 'Original verified posting')!;
  expect(original).toBeDefined();
  expect(comparison!.contains(original)).toBe(false);
  original.open = true;
  expect(original.textContent).toContain(source.sourceUrl);
  expect(original.textContent).toContain(source.identity.postingId);
  expect(original.textContent).toContain(source.text);
}

async function preparePersonal(view: ReturnType<typeof mountedGoal>, surface: 'direct' | 'agent') {
  await view.openShelf(surface); view.click('Review opening'); await view.ready();
  view.click('Review for this goal'); enterLocalCriterion(view.host);
  view.click('Use Career profile'); await view.ready();
  [...view.host.querySelectorAll('label')].find(row => row.textContent?.includes(fact.contribution))!.querySelector('input')!.click();
  view.click('Review assessment'); await view.ready();
}

it.each([
  ['direct', 'save'], ['agent', 'save'], ['direct', 'lost reply'], ['agent', 'lost reply'],
] as const)('places the original %s parent first from a confirmed personal %s', async (surface, mode) => {
  const { reader, personalAssessment: service } = personalFixture();
  const view = mountedGoal(() => reader);
  const label = surface === 'direct' ? 'Back to goal' : 'Back to agent session';
  try {
    await preparePersonal(view, surface);
    const back = find(view.host, label);
    const originalPlacement = back.parentElement;
    const searchReturn = find(view.host, 'Back to search results');
    const makeReceipt = (request: OriginalAssessment['request']) => personalResultWithUnresolved(request, service.review.mock.calls[0][1]);
    service.assess.mockImplementationOnce(async request => {
      if (mode === 'lost reply') throw 'write_outcome_unknown';
      return makeReceipt(request);
    });
    view.click('Assess for Electrical engineering'); await view.ready();
    const request = service.assess.mock.calls[0][0];
    if (mode === 'lost reply') {
      expect(back.parentElement).toBe(originalPlacement);
      service.check.mockImplementationOnce(async input => makeReceipt(input));
      view.click('Check this assessment'); await view.ready();
      expect(service.check).toHaveBeenCalledExactlyOnceWith(request);
    } else expect(service.check).not.toHaveBeenCalled();
    const result = confirmedReturn(view.host, back, label);
    expect(searchReturn.isConnected).toBe(true);
    readSavedEvidence(result);
    expect(service.assess).toHaveBeenCalledExactlyOnceWith(request);
    expect(service.review).toHaveBeenCalledTimes(1);
    back.focus(); back.click(); await view.ready();
    expect(back.isConnected).toBe(false);
    expect(document.activeElement?.textContent).toBe('Previously verified openings');
    if (surface === 'agent') expect(find(view.host, 'Back to goal')).toBeDefined();
    else expect(view.host.querySelector('h1')?.textContent).toBe(goal.title);
    expect(service.assess).toHaveBeenCalledTimes(1);
  } finally { view.app.dispose(); }
});

it.each(['direct', 'agent'] as const)('recovers the original %s personal decision in Direct History beside its own return', async surface => {
  const { reader, personalAssessment: service } = personalFixture();
  const historyPage = vi.fn(async () => ({ rows: [] as Array<{ goalId: string; request: OriginalAssessment['request']; source: typeof source; title: string; posting: string; observedAt: number }>, next: null }));
  const view = mountedGoal(() => ({ ...reader, history: { ...service, historyPage } }));
  try {
    await preparePersonal(view, surface);
    view.click('Assess for Electrical engineering'); await view.ready();
    const request = service.assess.mock.calls[0][0];
    const saved = personalResultWithUnresolved(request, service.review.mock.calls[0][1]);
    view.click(surface === 'agent' ? 'Back to agent session' : 'Back to goal'); await view.ready();
    if (surface === 'agent') { view.click('Back to goal'); await view.ready(); }
    historyPage.mockResolvedValueOnce({ rows: [{ goalId: goal.id, request, source, title: source.title,
      posting: source.identity.postingId, observedAt: source.observedAt }], next: null });
    service.check.mockResolvedValueOnce(saved);
    view.click('Requirements and evidence for previously verified openings'); await view.ready();
    const back = find(view.host, 'Back to goal');
    const row = [...view.host.querySelectorAll('button')].find(b => b.textContent?.startsWith('Read assessment ·'))!;
    row.focus(); row.click(); await view.ready();
    const result = confirmedReturn(view.host, back, 'Back to goal');
    readSavedEvidence(result);
    expect(service.assess).toHaveBeenCalledExactlyOnceWith(request);
    expect(service.check).toHaveBeenCalledExactlyOnceWith(request);
    expect(find(view.host, 'Back to agent session')).toBeUndefined();
    back.focus(); back.click(); await view.ready();
    expect(document.activeElement?.textContent).toBe('Requirements and evidence for previously verified openings');
    expect(service.check).toHaveBeenCalledTimes(1);
  } finally { view.app.dispose(); }
});

async function openSavedAssessmentReturn() {
  const { reader, personalAssessment: service } = personalFixture();
  const request: OriginalAssessment['request'] = { review: { version: 1, operationId: first, contextId: second,
    contextRevision: 1, reference, completeness: [] }, reviewDigest: 'a'.repeat(64) };
  const history = { ...service, history: async () => [{ goalId: goal.id, request, source,
    title: source.title, posting: source.identity.postingId, observedAt: source.observedAt }] };
  const view = mountedGoal(() => ({ ...reader, history }));
  try {
    service.check.mockResolvedValueOnce(personalResultWithUnresolved(request, criteria));
    await view.ready();
    view.host.querySelector<HTMLButtonElement>('[data-action=open-recent]')!.click(); await view.ready();
    view.click('Requirements and evidence for previously verified openings'); await view.ready();
    const back = find(view.host, 'Back to goal');
    const row = [...view.host.querySelectorAll('button')].find(button => button.textContent?.startsWith('Read assessment ·'))!;
    row.focus(); row.click(); await view.ready();
    const result = confirmedReturn(view.host, back, 'Back to goal');
    const heading = document.activeElement as HTMLElement;
    const outcome = [...result.querySelectorAll('p')].find(node => node.textContent === 'At assessment · Needs review')!;
    return { view, service, request, back, heading, outcome };
  } catch (error) { view.app.dispose(); throw error; }
}

type ReturnLayout = { heading: [number, number]; outcome: [number, number]; back: [number, number]; height: number; offset: number };
const clippedReturn: ReturnLayout = { heading: [365, 39], outcome: [414, 18], back: [432.015625, 48], height: 480, offset: 0 };
const enlargedReturn: ReturnLayout = { heading: [-100, 84], outcome: [3, 58], back: [75, 96], height: 420, offset: 12 };
const visibleReturn: ReturnLayout = { heading: [240, 56], outcome: [305, 22], back: [340, 60], height: 480, offset: 0 };

// jsdom supplies focus events but no native layout. Model the post-Tab client
// rectangles and make subsequent measurements reflect real scroll movement.
function assessmentReturnGeometry(elements: Pick<Awaited<ReturnType<typeof openSavedAssessmentReturn>>, 'heading' | 'outcome' | 'back'>, initial: ReturnLayout) {
  let box = initial, position = 500;
  const origin = position;
  const oldScroll = Object.getOwnPropertyDescriptor(window, 'scrollY')!;
  const oldViewport = Object.getOwnPropertyDescriptor(window, 'visualViewport');
  Object.defineProperty(window, 'scrollY', { configurable: true, get: () => position });
  Object.defineProperty(window, 'visualViewport', { configurable: true, get: () => ({ height: box.height, offsetTop: box.offset }) });
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((options: ScrollToOptions | number, y?: number) => {
    const top = typeof options === 'number' ? y : options.top;
    if (top !== undefined) position = top;
  });
  const bounds = (['heading', 'outcome', 'back'] as const).map(key => vi.spyOn(elements[key], 'getBoundingClientRect')
    .mockImplementation(() => new DOMRect(20, box[key][0] + origin - position, key === 'back' ? 140 : 540, box[key][1])));
  return { scroll, position: () => position,
    reshape(next: ReturnLayout) { box = next; window.dispatchEvent(new Event('resize')); },
    moveByPerson(distance: number) {
      position += distance; window.dispatchEvent(new Event('wheel')); window.dispatchEvent(new Event('scroll'));
    },
    restore() {
      for (const bound of bounds) bound.mockRestore();
      scroll.mockRestore(); Object.defineProperty(window, 'scrollY', oldScroll);
      if (oldViewport) Object.defineProperty(window, 'visualViewport', oldViewport); else Reflect.deleteProperty(window, 'visualViewport');
    },
  };
}

function tabToAssessmentReturn(heading: HTMLElement, back: HTMLButtonElement) {
  const key = { key: 'Tab', code: 'Tab', bubbles: true, cancelable: true };
  if (heading.dispatchEvent(new KeyboardEvent('keydown', key)) && document.activeElement === heading) back.focus();
  (document.activeElement ?? back).dispatchEvent(new KeyboardEvent('keyup', key));
}

it.each([['compact ordinary text', clippedReturn], ['enlarged text with the outcome above the client', enlargedReturn]] as const)(
  'reveals the entire keyboard outline and assessment outcome on the first History Tab at %s', async (_name, geometry) => {
    const { view, service, request, back, heading, outcome } = await openSavedAssessmentReturn();
    const layout = assessmentReturnGeometry({ heading, outcome, back }, geometry);
    try {
      tabToAssessmentReturn(heading, back); await view.ready();
      expect(document.activeElement).toBe(back);
      const bounds = back.getBoundingClientRect(), answer = outcome.getBoundingClientRect();
      // The visible outline extends 3px plus the 3px outline offset.
      expect(bounds.top - 6).toBeGreaterThanOrEqual(geometry.offset);
      expect(bounds.bottom + 6).toBeLessThanOrEqual(geometry.offset + geometry.height);
      expect(answer.top).toBeGreaterThanOrEqual(geometry.offset);
      expect(answer.bottom).toBeLessThanOrEqual(geometry.offset + geometry.height);
      expect(layout.scroll).toHaveBeenCalledTimes(1);
      back.click(); await view.ready();
      expect(document.activeElement?.textContent).toBe('Requirements and evidence for previously verified openings');
      expect(service.check).toHaveBeenCalledExactlyOnceWith(request);
      expect(service.assess).not.toHaveBeenCalled();
    } finally { layout.restore(); view.app.dispose(); }
  });

it.each(['pointer press', 'later pointer press', 'later scroll', 'selection', 'later focus'] as const)(
  'does not move the relocated History return underneath a %s', async interruption => {
    const { view, service, request, back, heading, outcome } = await openSavedAssessmentReturn();
    const layout = assessmentReturnGeometry({ heading, outcome, back }, interruption === 'pointer press' ? clippedReturn : visibleReturn);
    const selection = document.getSelection()!;
    try {
      let selectedText = '';
      let focus: Element = back;
      if (interruption === 'pointer press') {
        // A primary press may hit the label inside the actual button.
        const label = document.createElement('span'); label.textContent = back.textContent; back.replaceChildren(label);
        label.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, buttons: 1, pointerId: 7, isPrimary: true }));
        back.focus(); await view.ready();
        expect(layout.scroll).not.toHaveBeenCalled();
        label.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, button: 0, pointerId: 7, isPrimary: true }));
      } else {
        tabToAssessmentReturn(heading, back); await view.ready();
        expect(layout.scroll).not.toHaveBeenCalled();
        if (interruption === 'later pointer press') {
          outcome.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, buttons: 1, pointerId: 7, isPrimary: true }));
        } else if (interruption === 'later scroll') layout.moveByPerson(-120);
        else if (interruption === 'selection') {
          const range = document.createRange(); range.setStart(heading.firstChild!, 0); range.setEnd(outcome.firstChild!, 13);
          selection.removeAllRanges(); selection.addRange(range);
          document.dispatchEvent(new Event('selectionchange')); selectedText = selection.toString();
          expect(selectedText).not.toBe('');
        } else {
          focus = nextAssessmentStop(view.host, back)!; (focus as HTMLElement).focus();
        }
        const position = layout.position();
        layout.reshape(clippedReturn); await view.ready();
        expect(layout.position()).toBe(position);
        if (interruption === 'later pointer press') {
          outcome.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, button: 0, pointerId: 7, isPrimary: true }));
        }
      }
      await view.ready();
      expect(document.activeElement).toBe(focus);
      expect(layout.scroll).not.toHaveBeenCalled();
      if (selectedText) expect(selection.toString()).toBe(selectedText);
      if (interruption === 'pointer press') {
        back.click(); await view.ready();
        expect(document.activeElement?.textContent).toBe('Requirements and evidence for previously verified openings');
      }
      expect(service.check).toHaveBeenCalledExactlyOnceWith(request);
      expect(service.assess).not.toHaveBeenCalled();
    } finally { selection.removeAllRanges(); layout.restore(); view.app.dispose(); }
  });

it.each(['return press', 'results press', 'selection', 'blur'] as const)('leaves the live parent in place when a personal save is interrupted by %s', async interruption => {
  const { reader, personalAssessment: service } = personalFixture();
  const view = mountedGoal(() => reader);
  try {
    await preparePersonal(view, 'direct');
    const back = find(view.host, 'Back to goal'), results = find(view.host, 'Back to search results');
    const placement = back.parentElement, following = back.nextSibling;
    let release!: () => void;
    const held = new Promise<void>(resolve => { release = resolve; });
    service.assess.mockImplementationOnce(async request => { await held; return personalResultWithUnresolved(request, service.review.mock.calls[0][1]); });
    view.click('Assess for Electrical engineering');
    let pressed: HTMLElement | null = null;
    let selectedText = '';
    if (interruption.endsWith('press')) {
      pressed = interruption === 'return press' ? back : results;
      pressed.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0, buttons: 1 }));
      pressed.focus();
    } else if (interruption === 'selection') {
      const excerpt = [...view.host.querySelectorAll('blockquote')].find(node => node.textContent === source.text)!;
      const selection = document.getSelection()!;
      const range = document.createRange(); range.selectNodeContents(excerpt);
      selection.removeAllRanges(); selection.addRange(range);
      document.dispatchEvent(new Event('selectionchange')); selectedText = selection.toString();
    } else window.dispatchEvent(new Event('blur'));
    release(); await view.ready();
    expect(back.parentElement).toBe(placement);
    expect(back.nextSibling).toBe(following);
    if (pressed) {
      expect(document.activeElement).toBe(pressed);
      pressed.dispatchEvent(new MouseEvent('pointerup', { bubbles: true, button: 0 }));
      pressed.click(); await view.ready();
    }
    if (selectedText) {
      expect(document.getSelection()?.toString()).toBe(selectedText);
      document.getSelection()?.removeAllRanges();
    }
    expect(service.assess).toHaveBeenCalledTimes(1);
    expect(service.check).not.toHaveBeenCalled();
  } finally { view.app.dispose(); }
});

it.each(['unknown save', 'empty Check'] as const)('keeps the pressed results route unchanged through an interrupted %s reply', async mode => {
  const { reader, personalAssessment: service } = personalFixture();
  const view = mountedGoal(() => reader);
  try {
    await preparePersonal(view, 'direct');
    let reply!: () => void;
    if (mode === 'unknown save') {
      service.assess.mockImplementationOnce(() => new Promise((_resolve, reject) => {
        reply = () => reject('write_outcome_unknown');
      }));
      view.click('Assess for Electrical engineering');
    } else {
      service.assess.mockRejectedValueOnce('write_outcome_unknown');
      view.click('Assess for Electrical engineering'); await view.ready();
      service.check.mockImplementationOnce(() => new Promise(resolve => { reply = () => resolve(null); }));
      view.click('Check this assessment');
    }
    await view.ready();
    const results = find(view.host, 'Back to search results');
    const originalPlacement = results.parentElement;
    const assessment = view.host.querySelector('.personal-opening-assessment')!;
    const before = assessment.textContent;
    const originalControls = [...assessment.querySelectorAll('button')];
    results.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0, buttons: 1 }));
    results.focus();
    reply(); await view.ready();
    // These are the actual predecessors in the pressed control's flow. No
    // change to them before release means no newly inserted Check or review.
    expect(assessment.textContent).toBe(before);
    expect([...assessment.querySelectorAll('button')]).toEqual(originalControls);
    expect(results.parentElement).toBe(originalPlacement);
    expect(document.activeElement).toBe(results);
    results.dispatchEvent(new MouseEvent('pointerup', { bubbles: true, button: 0 }));
    results.click(); await view.ready();
    expect(results.isConnected).toBe(false);
    expect(find(view.host, 'Review opening')).toBeDefined();
    expect(service.assess).toHaveBeenCalledTimes(1);
    expect(service.check).toHaveBeenCalledTimes(mode === 'unknown save' ? 0 : 1);
  } finally { view.app.dispose(); }
});

it('preserves selected personal review text after a definitive stale-evidence refusal without re-enabling Save', async () => {
  const { reader, personalAssessment: service } = personalFixture();
  const view = mountedGoal(() => reader);
  try {
    await preparePersonal(view, 'direct');
    let reject!: (error: unknown) => void;
    service.assess.mockImplementationOnce(() => new Promise((_resolve, fail) => { reject = fail; }));
    view.click('Assess for Electrical engineering'); await view.ready();
    const summary = view.host.querySelector('.personal-assessment-review')!;
    const title = summary.querySelector('h3')!;
    const detail = [...summary.querySelectorAll('p')].find(p => p.textContent?.includes(source.title)) ?? summary.querySelector('p')!;
    const selection = document.getSelection()!;
    const range = document.createRange();
    range.setStart(title.firstChild!, 0);
    range.setEnd(detail, detail.childNodes.length);
    selection.removeAllRanges(); selection.addRange(range);
    document.dispatchEvent(new Event('selectionchange'));
    const expected = selection.toString();
    expect(expected).not.toBe('');
    reject('stale_evidence'); await view.ready();
    expect(title.isConnected && detail.isConnected).toBe(true);
    expect(selection.toString()).toBe(expected);
    expect(view.host.textContent).toContain('The reviewed evidence changed');
    const save = find(view.host, 'Assess for Electrical engineering');
    if (save) {
      expect(save.disabled || save.getAttribute('aria-disabled') === 'true').toBe(true);
      save.click();
    }
    expect(service.assess).toHaveBeenCalledTimes(1);
    expect(service.check).not.toHaveBeenCalled();
    selection.removeAllRanges();
  } finally { view.app.dispose(); }
});

it('clears lost personal authority immediately even during a held results press', async () => {
  const { reader, personalAssessment: service } = personalFixture();
  const view = mountedGoal(() => reader);
  try {
    await preparePersonal(view, 'direct');
    let reject!: (error: unknown) => void;
    service.assess.mockImplementationOnce(() => new Promise((_resolve, fail) => { reject = fail; }));
    view.click('Assess for Electrical engineering'); await view.ready();
    const results = find(view.host, 'Back to search results');
    results.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0, buttons: 1 }));
    results.focus();
    reject(new VerifiedOpeningEntryUnavailable()); await view.ready();
    expect(view.host.querySelector('.personal-opening-assessment')).toBeNull();
    expect(view.host.textContent).not.toContain(fact.contribution);
    expect(view.host.textContent).toContain('current applicant could not be confirmed');
    expect(find(view.host, 'Back to goal')).toBeDefined();
    expect(service.assess).toHaveBeenCalledTimes(1);
    expect(service.check).not.toHaveBeenCalled();
  } finally { view.app.dispose(); }
});

it('does not insert a late personal History result before an already focused parent exit', async () => {
  const { reader, personalAssessment: service } = personalFixture();
  const request: OriginalAssessment['request'] = { review: { version: 1, operationId: first, contextId: second,
    contextRevision: 1, reference, completeness: [] }, reviewDigest: 'a'.repeat(64) };
  const entryHistory = { ...service, history: async () => [{ goalId: goal.id, request, source,
    title: source.title, posting: source.identity.postingId, observedAt: source.observedAt }] };
  const view = mountedGoal(() => ({ ...reader, history: entryHistory }));
  try {
    await view.ready();
    view.host.querySelector<HTMLButtonElement>('[data-action=open-recent]')!.click(); await view.ready();
    view.click('Requirements and evidence for previously verified openings'); await view.ready();
    let release!: (receipt: VerifiedAssessmentReceipt) => void;
    service.check.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    const row = [...view.host.querySelectorAll('button')].find(b => b.textContent?.startsWith('Read assessment ·'))!;
    const back = find(view.host, 'Back to goal');
    const placement = back.parentElement;
    row.focus(); row.click(); await view.ready();
    // JSDOM cannot perform native Tab. Focus the actual following Back control,
    // just as an ordinary Tab would do while this first row's answer is pending.
    expect(nextAssessmentStop(view.host, row)).toBe(back);
    back.focus();
    release(personalResultWithUnresolved(request, criteria)); await view.ready();
    const resultHeading = [...view.host.querySelectorAll('h3')].find(h => h.textContent === 'Requirements and evidence for Electrical engineering')!;
    expect(resultHeading).toBeDefined();
    expect(back.parentElement).toBe(placement);
    expect(document.activeElement).toBe(back);
    expect(back.compareDocumentPosition(resultHeading) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(view.host.textContent).toContain('Unresolved posting requirements');
    back.click(); await view.ready();
    expect(document.activeElement?.textContent).toBe('Requirements and evidence for previously verified openings');
    expect(service.check).toHaveBeenCalledExactlyOnceWith(request);
    expect(service.assess).not.toHaveBeenCalled();
  } finally { view.app.dispose(); }
});

it('keeps the focused sibling pending Check and the third prepared draft while an earlier receipt settles', async () => {
  const { reader, personalAssessment: service } = personalFixture();
  service.assess.mockRejectedValue('write_outcome_unknown');
  const view = mountedGoal(() => reader);
  const third = '86e6f607-50d5-42ec-b61b-cd19968a5ba0';
  try {
    await view.openShelf('direct'); view.click('Review opening'); await view.ready();
    view.click('Review for this goal'); enterLocalCriterion(view.host);
    view.click('Review assessment'); await view.ready();
    view.click('Assess for Electrical engineering'); await view.ready();
    const originalA = service.assess.mock.calls[0][0];
    const planA = service.review.mock.calls[0][1];
    view.click('Check this assessment'); await view.ready(); view.click('Start a new review');
    service.review.mockImplementationOnce(async (_reference, plan, completeness) => ({
      receipt: { review: { ...originalA.review, operationId: second, completeness }, reviewDigest: 'b'.repeat(64), criteria: plan, observation: source }, facts: [],
    }));
    enterLocalCriterion(view.host); view.click('Review assessment'); await view.ready();
    view.click('Assess for Electrical engineering'); await view.ready();
    const originalB = service.assess.mock.calls[1][0];
    view.click('Check this assessment'); await view.ready(); view.click('Start a new review');
    service.review.mockImplementationOnce(async (_reference, plan, completeness) => ({
      receipt: { review: { ...originalA.review, operationId: third, completeness }, reviewDigest: 'c'.repeat(64), criteria: plan, observation: source }, facts: [],
    }));
    enterLocalCriterion(view.host); view.click('Review assessment'); await view.ready();
    const activeDraft = find(view.host, 'Assess for Electrical engineering');
    const pending = (id: string) => [...view.host.querySelectorAll<HTMLButtonElement>('button[aria-label]')]
      .find(button => button.getAttribute('aria-label')?.endsWith(id))!;
    const a = pending(originalA.review.operationId), b = pending(originalB.review.operationId);
    let release!: (receipt: VerifiedAssessmentReceipt) => void;
    service.check.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    a.focus(); a.click(); b.focus(); await view.ready();
    const receipt = result(originalA);
    receipt.decision.assessment.plan = planA;
    receipt.decision.personal = { assessedAt: source.observedAt + 1, facts: [] };
    release(receipt); await view.ready();
    expect(a.isConnected).toBe(false);
    expect(pending(originalB.review.operationId)).toBe(b);
    expect(document.activeElement).toBe(b);
    expect(find(view.host, 'Assess for Electrical engineering')).toBe(activeDraft);
    expect(activeDraft.getAttribute('aria-disabled')).not.toBe('true');
    b.click(); await view.ready();
    expect(service.check).toHaveBeenLastCalledWith(originalB);
    expect(service.assess).toHaveBeenCalledTimes(2);
  } finally { view.app.dispose(); }
});

it.each([
  ['direct', 'missing selection', 'intentional focus move'],
  ['agent', 'replacement', 'intentional focus move'],
  ['agent', 'changed summary', 'intentional focus move'],
  ['agent', 'replacement', 'Connections round trip'],
  ['agent', 'missing selection', 'Settings round trip'],
  ['agent', 'changed summary', 'Settings round trip'],
  ['agent', 'missing selection', 'Connections round trip'],
] as const)('returns to %s History after a Browser packet encounters a %s during a %s', async (surface, change, transition) => {
  const peer = capturedApplicationPeer(true);
  const original = peer.session();
  const throughSettings = transition !== 'intentional focus move';
  const replacement = change === 'missing selection' ? null : change === 'replacement'
    ? original.vacancies.find(item => item.provider === 'Browser' && item.id !== browserVacancy.id)!
    : { ...browserVacancy, employer: 'Corrected synthetic employer' };
  const current: AgentSnapshot = {
    ...original, revision: original.revision + 1, packet: null,
    context: { ...original.context, selectedVacancy: replacement, selectedVacancyId: replacement?.id ?? null },
    vacancies: original.vacancies.map(item => replacement && item.id === replacement.id ? replacement : item),
  };
  const { reader, personalAssessment: service } = personalFixture();
  const historyPage = vi.fn(async () => ({
    rows: service.assess.mock.calls.map(([request]) => ({ goalId: packetGoal.id, request, source,
      title: source.title, posting: source.identity.postingId, observedAt: source.observedAt })),
    next: null,
  }));
  function savedAssessment(request: OriginalAssessment['request']) {
    const saved = personalResultWithUnresolved(request, service.review.mock.calls[0][1]);
    saved.decision.goalId = packetGoal.id;
    saved.decision.assessment.binding.goalId = packetGoal.id;
    return saved;
  }
  service.assess.mockImplementation(async request => savedAssessment(request));
  service.check.mockImplementation(async request => savedAssessment(request));

  let readAfterPacket = false;
  let continuedReads = 0;
  let release!: () => void;
  const held = new Promise<void>(resolve => { release = resolve; });
  const native = async (command: string, args?: Record<string, unknown>) => {
    if (command === 'get_goal_agent_session' && readAfterPacket) {
      expect(args).toEqual({ input: { goalId: packetGoal.id } });
      if (++continuedReads === 1) {
        await held;
        if (throughSettings) return structuredClone(original);
      }
      return structuredClone(current);
    }
    return peer.native(command, args);
  };
  mockIPC((command, args) => native(command, args as Record<string, unknown> | undefined), { shouldMockEvents: true });
  const host = document.body.appendChild(document.createElement('main'));
  const elsewhere = document.body.appendChild(document.createElement('button'));
  const app = mountApp(host, {
    entrance: false, adapter: peer.goals, verifiedOpenings: () => ({ ...reader, history: { ...service, historyPage } }),
    inboxAdapter: createBrowserInbox(native), agentAdapter: createAgentAdapter(native),
    readAgentChoices: async () => ({ models: [], accounts: [] }),
    readCampaignShortlist: peer.readCampaignShortlist, careerDocumentsInvoke: peer.careerDocumentsInvoke,
    connectionInvoke: async command => {
      if (command === 'get_provider_catalog_state') return 'currentOrAbsent';
      if (command === 'list_provider_connections') return [];
      if (command === 'read_provider_connection_action') return { state: 'none', requestId: null, result: null };
      throw new Error('Unexpected Connections action ' + command);
    },
  });
  const ready = () => new Promise(resolve => setTimeout(resolve, 0));
  async function press(label: string, scope = host) {
    const control = find(scope, label);
    expect(control, label).toBeDefined();
    control.focus(); control.click(); await ready();
  }
  async function agent() { await press('Open agent session'); }
  const historyLabel = 'Requirements and evidence for previously verified openings';
  const parentLabel = surface === 'agent' ? 'Back to agent session' : 'Back to goal';
  const prepareLabel = 'Prepare or reopen CV and letter';
  try {
    await ready();
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click(); await ready();
    if (surface === 'agent') { await agent(); await press('Choose a source'); }
    await press('Previously verified openings'); await press('Review opening');
    expect(host.textContent).toContain(source.text);
    await press('Review for this goal');
    enterLocalCriterion(host);
    await press('Use Career profile');
    [...host.querySelectorAll('label')].find(row => row.textContent?.includes(fact.contribution))!.querySelector('input')!.click();
    await press('Review assessment');
    await press('Assess for ' + packetGoal.title);
    readSavedEvidence(confirmedReturn(host, find(host, parentLabel), parentLabel, packetGoal.title));
    const request = service.assess.mock.calls[0][0];
    await press(parentLabel);

    if (surface === 'direct') await agent();
    await press(prepareLabel);
    const panel = host.querySelector<HTMLElement>('.packet-editor')!;
    const version = [...panel.querySelectorAll<HTMLButtonElement>('button')]
      .find(button => button.textContent?.startsWith('Open saved version ' + version2.version))!;
    expect(version).toBeDefined();
    version.focus(); version.click(); await ready();
    const use = find(host, 'Use this version in agent session');
    expect(use).toBeDefined();
    readAfterPacket = true;
    use.focus(); use.click();
    await ready();
    expect(continuedReads).toBe(1);
    let retainedFocus = elsewhere;
    if (throughSettings) {
      const connections = transition === 'Connections round trip';
      const opener = connections ? 'Open Connections' : 'Settings';
      await press(opener);
      expect(host.querySelector(connections ? '.connection-settings' : '[data-action="back-settings"]')).not.toBeNull();
      expect(continuedReads).toBe(1);
      await press(connections ? 'Back to Settings' : 'Back');
      expect(continuedReads).toBe(2);
      retainedFocus = find(host, opener);
      expect(document.activeElement).toBe(retainedFocus);
      expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
      expect(host.textContent).toMatch(/Browser listing is no longer the current choice/i);
    } else elsewhere.focus();
    release(); await ready();

    expect(document.activeElement).toBe(retainedFocus);
    expect(host.querySelector('.packet-editor')).toBeNull();
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
    const notices = [...host.querySelectorAll('[role="alert"], [role="status"]')];
    const notice = notices.find(item => /(?:vacancy|selection|listing).*(?:changed|no longer|missing)|(?:changed|no longer|missing).*(?:vacancy|selection|listing)/i.test(item.textContent ?? ''));
    expect(notice).toBeDefined();
    const warning = notice!.textContent!;
    const packetReads = peer.requestsBy('get_application_packet').length;
    expect(packetReads).toBe(1);

    if (surface === 'direct') await press('Back to goal');
    await press(historyLabel);
    const back = find(host, parentLabel);
    const row = [...host.querySelectorAll('button')].find(button => button.textContent?.startsWith('Read assessment ·'))!;
    expect(row).toBeDefined();
    row.focus(); row.click(); await ready();
    readSavedEvidence(confirmedReturn(host, back, parentLabel, packetGoal.title));
    if (surface === 'agent') {
      back.focus();
      back.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
      back.click(); await ready();
      const restored = find(host, historyLabel);
      expect(document.activeElement).toBe(restored);
      const repeat = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true });
      expect(restored.dispatchEvent(repeat)).toBe(false);
      restored.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
    } else await press(parentLabel);
    expect(document.activeElement?.textContent).toBe(historyLabel);
    expect(host.textContent).toContain(packetGoal.title);
    expect(host.textContent).not.toContain(warning);
    expect(host.querySelector('.packet-editor')).toBeNull();
    expect(service.assess).toHaveBeenCalledExactlyOnceWith(request);
    expect(service.check).toHaveBeenCalledExactlyOnceWith(request);
    expect(peer.requestsBy('get_application_packet')).toHaveLength(packetReads);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
    expect(peer.unexpected).toEqual([]);
  } finally { release(); app.dispose(); clearMocks(); }
});
